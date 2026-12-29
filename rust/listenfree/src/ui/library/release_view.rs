use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use cntp_i18n::{tr, trn};
use gpui::*;
use prelude::FluentBuilder;
use rustc_hash::FxHashMap;

use crate::ui::{
    app::Pool,
    caching::meliora_cache,
    components::{scrollbar::{ScrollableHandle, floating_scrollbar},managed_image::CurrentArtwork},
    library::{
        EscapeBack, collection_summary::format_collection_summary,
        context_menus::play_from_track_listing,
    },
    library_table::listenfree_song_layout::{SongNavAction, resolve_song_nav_action},
    models::{Models, PlaybackInfo, is_track_available_snapshot},
    scroll_follow::SmoothScrollFollow,
    util::{create_or_retrieve_view, prune_views, reduced_motion_enabled},
};
use meliora_library::{
    db,
    types::{
        Album, DATE_PRECISION_FULL_DATE, DATE_PRECISION_YEAR, DATE_PRECISION_YEAR_MONTH, DBString,
        Track,
    },
};
use meliora_playback::thread::PlaybackState;
use meliora_ui_core::selection::{TrackSelectionState, is_primary_modifier};

mod listenfree_layout;
mod listenfree_panel;

use listenfree_layout::{
    self as layout, AlbumWindowMode, ReleaseTableLayout, compute_album_window_layout,
    compute_release_table_layout, extract_album_year, format_album_year_and_tracks,
    resolve_album_title, resolve_release_action_state, size_changed,
};
use listenfree_panel::{
    AlbumMetaProps, ReleaseTrackRow, render_album_menu_trigger, render_album_meta_column,
    render_album_window_surface, render_close_button, render_release_table_header,
};

const RELEASE_SCROLL_ANIMATION_DURATION: Duration = Duration::from_millis(250);

/// 变高虚拟化列表的过绘带（视口上下额外渲染的像素）：约一行标准 `SongRow` 高度（62px）。
const LIST_OVERDRAW_PX: f32 = layout::NORMAL_ROW_HEIGHT;

/// 未测量条目的统一高度提示：对齐 `SongRow.qml` 标准行高（62px）。
const ROW_HEIGHT_HINT_PX: f32 = layout::NORMAL_ROW_HEIGHT;

/// 列表条目总数：头部占 0、曲目 i 在条目 i+1、页脚在条目 n+1（空专辑即
/// 头部 + 页脚两条，与占位条目始终存在的既有映射不变量一致）。
fn release_list_item_count(track_count: usize) -> usize {
    track_count + 2
}

/// 曲目索引 → 列表条目：头部占条目 0，所以曲目 i 在条目 i+1。
fn track_list_index(track_index: usize) -> usize {
    track_index + 1
}

/// 判定第 `index` 首曲目是否渲染组头：专辑首曲 / 每张碟的 1 号轨 / 碟号变化处。
/// 纯函数（供测试与按需装配共用）。
fn track_is_group_start(tracks: &[Track], index: usize) -> bool {
    let track = &tracks[index];
    index == 0
        || track.track_number == Some(1)
        || tracks
            .get(index - 1)
            .is_some_and(|t| t.disc_number != track.disc_number)
}

/// 后台加载落地前显示的占位：此刻只知道 id，其余字段等 `reload` 完成时填入。
/// 被删除的专辑持续渲染空发行页，而不是把 UI 线程 panic 掉。
fn placeholder_album(album_id: i64) -> Album {
    Album {
        id: album_id,
        title: DBString::from(""),
        artist_display_override: None,
        release_date: None,
        date_precision: None,
        label: None,
        catalog_number: None,
        isrc: None,
        vinyl_numbering: false,
    }
}

fn release_filter_index(tracks:&[Track],album:&str,album_artist:&str)->meliora_ui_core::route_filter::RouteFilterIndex {
    use meliora_ui_core::route_filter::{RouteFilterIndex,FilterText};
    RouteFilterIndex::new(tracks.iter().map(|track|{
        let title=track.title.0.to_string();
        let artist=track.artist_names.as_ref().map(|a|a.0.as_ref()).filter(|s|!s.trim().is_empty()).unwrap_or(album_artist);
        (track.id,FilterText::new(title,[artist.to_owned(),album.to_owned()]))
    }))
}

/// 曲目行的按需装配参数：虚拟化 `gpui::list()` 只对「可见 + 过绘」条目运行
/// `render_item`，行实体按需建进 `ReleaseView::row_views`，滚出带外由 `prune_views` 修剪。
struct TrackListing {
    tracks: Arc<Vec<Track>>,
    album_title: SharedString,
    album_artist: Option<DBString>,
    vinyl_numbering: bool,
    selection: Entity<TrackSelectionState<i64>>,
    table_focus_handle: FocusHandle,
    table_layout: Entity<ReleaseTableLayout>,
}

impl TrackListing {
    fn new(
        tracks: Arc<Vec<Track>>,
        album_title: SharedString,
        album_artist: Option<DBString>,
        vinyl_numbering: bool,
        selection: Entity<TrackSelectionState<i64>>,
        table_focus_handle: FocusHandle,
        table_layout: Entity<ReleaseTableLayout>,
    ) -> Self {
        Self {
            tracks,
            album_title,
            album_artist,
            vinyl_numbering,
            selection,
            table_focus_handle,
            table_layout,
        }
    }

    fn build_row(&self, index: usize, cx: &mut App) -> Entity<ReleaseTrackRow> {
        ReleaseTrackRow::new(
            cx,
            self.tracks[index].clone(),
            index,
            track_is_group_start(&self.tracks, index),
            self.vinyl_numbering,
            self.album_title.clone(),
            self.album_artist.clone(),
            self.tracks.clone(),
            self.selection.clone(),
            self.table_focus_handle.clone(),
            self.table_layout.clone(),
        )
    }
}

pub struct ReleaseView {
    album: Arc<Album>,
    artist_name: Option<DBString>,
    all_tracks: Arc<Vec<Track>>,
    all_tracks_available: Arc<Vec<bool>>,
    route_query: String,
    route_suggestions:Vec<String>,
    route_index: meliora_ui_core::route_filter::RouteFilterIndex,
    tracks: Arc<Vec<Track>>,
    /// 逐曲目的可用性，加载时算一次，而不是每帧 N 次 stat。
    tracks_available: Arc<Vec<bool>>,
    track_listing: Arc<TrackListing>,
    /// 按列表条目缓存（键 = 条目 idx，曲目 i 在条目 i+1）的有界行实体缓存。
    row_views: Entity<FxHashMap<usize, Entity<ReleaseTrackRow>>>,
    /// 上一次装配到达的条目，供 `prune_views` 计算修剪带。
    render_counter: Entity<usize>,
    /// 变高虚拟化列表状态（`gpui::list`）。
    list_state: ListState,
    /// 每次加载自增，使晚于新一轮完成的慢加载不能覆盖新结果。
    load_generation: u64,
    /// 首次 `reload` 落地后置真，避免加载期间闪现占位文案或过早消费滚动恢复。
    loaded: bool,
    /// `canvas` 探针测得的实际可用内容区域宽高（已扣侧栏与可选队列面板）。
    measured_size: Option<(f32, f32)>,
    pending_measured_size: Rc<Cell<Option<(f32, f32)>>>,
    collection_morph: bool,
    collection_page_probe: Rc<Cell<Option<super::collection_morph::Frame>>>,
    collection_cover_probe: Rc<Cell<Option<super::collection_morph::Frame>>>,
    collection_artwork:CurrentArtwork,
    collection_fallback:Option<CurrentArtwork>,
    table_layout: Entity<ReleaseTableLayout>,
    selection: Entity<TrackSelectionState<i64>>,
    focus_handle: FocusHandle,
    collection_summary: SharedString,
    year_and_tracks: SharedString,
    release_info: Option<SharedString>,
    scroll_handle: ScrollableHandle,
    pending_scroll: Option<usize>,
    /// 导航历史要恢复的原始 offset y：等待 `loaded` 且 viewport 就绪后再写入。
    pending_restore: Option<f32>,
    restore_layout_frames: u8,
    scroll_follow: SmoothScrollFollow,
    scroll_frame_scheduled: bool,
    favorite_host:Entity<super::local_favorites::LocalFavorites>,
    has_available_tracks: bool,
    current_track_in_album: bool,
    menu_open: bool,
    track_ids: Rc<[i64]>,
    release_date_utc: Option<chrono::DateTime<chrono::Utc>>,
}

impl ReleaseView {
    pub(super) fn new(
        cx: &mut App,
        album_id: i64,
        target_track_id: Option<i64>,
        initial_scroll_offset: Option<f32>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let favorite_host=super::local_favorites::host(cx);
            cx.observe(&favorite_host,|_,_,cx|cx.notify()).detach();

            let playback_info = cx.global::<PlaybackInfo>();
            let current_track = playback_info.current_track.clone();
            let playback_state = playback_info.playback_state.clone();
            cx.observe(&current_track, |this: &mut Self, _, cx| {
                let in_album = this.compute_current_track_in_album(cx);
                if in_album != this.current_track_in_album {
                    this.current_track_in_album = in_album;
                    cx.notify();
                }
            })
            .detach();
            cx.observe(&playback_state, |_, _, cx| cx.notify()).detach();

            let placeholder = Arc::new(placeholder_album(album_id));
            let collection_summary = format_collection_summary(0, 0);
            let initial_window = compute_album_window_layout(
                layout::FALLBACK_PAGE_WIDTH,
                layout::FALLBACK_PAGE_HEIGHT,
            );
            let initial_table_layout = compute_release_table_layout(initial_window.list_width);
            let table_layout = cx.new(|_| initial_table_layout);
            let selection = cx.new(|_| TrackSelectionState::new());
            let focus_handle = cx.focus_handle();
            let list_state = ListState::new(2, ListAlignment::Top, px(LIST_OVERDRAW_PX));

            let mut this = Self {
                album: placeholder,
                artist_name: None,
                all_tracks: Arc::new(Vec::new()),
                all_tracks_available: Arc::new(Vec::new()),
                route_query:String::new(),
                route_suggestions:Vec::new(),
                route_index:Default::default(),
                tracks: Arc::new(Vec::new()),
                tracks_available: Arc::new(Vec::new()),
                track_listing: Arc::new(TrackListing::new(
                    Arc::new(Vec::new()),
                    SharedString::default(),
                    None,
                    false,
                    selection.clone(),
                    focus_handle.clone(),
                    table_layout.clone(),
                )),
                row_views: cx.new(|_| FxHashMap::default()),
                render_counter: cx.new(|_| 0),
                list_state: list_state.clone(),
                load_generation: 0,
                loaded: false,
                measured_size: None,
                pending_measured_size: Rc::new(Cell::new(None)),
                collection_morph: false,
                collection_page_probe: Rc::new(Cell::new(None)),
                collection_cover_probe: Rc::new(Cell::new(None)),
                collection_artwork:CurrentArtwork::default(),
                collection_fallback:None,
                table_layout,
                selection,
                focus_handle,
                collection_summary,
                year_and_tracks: SharedString::default(),
                release_info: None,
                scroll_handle: ScrollableHandle::List { state: list_state },
                pending_scroll: None,
                pending_restore: if target_track_id.is_none() {
                    initial_scroll_offset.filter(|y| y.is_finite() && *y != 0.0)
                } else {
                    None
                },
                restore_layout_frames: 0,
                scroll_follow: SmoothScrollFollow::new(RELEASE_SCROLL_ANIMATION_DURATION),
                scroll_frame_scheduled: false,
                favorite_host,
                has_available_tracks: false,
                current_track_in_album: false,
                menu_open: false,
                track_ids: Rc::from(Vec::new()),
                release_date_utc: None,
            };

            this.reload(cx, target_track_id);

            let nav=cx.global::<Models>().switcher_model.clone();
            cx.observe(&nav,|this:&mut Self,nav,cx|{
                if !this.loaded||!matches!(nav.read(cx).current(),super::ViewSwitchMessage::Release(id,_) if id==this.album.id){return;}
                let scope=super::ViewSwitchMessage::Release(this.album.id,None);
                let query=nav.read(cx).route_filter(scope).to_owned();
                if query!=this.route_query{
                    // Clamp the previous logical scroll position to the new real
                    // row count instead of reusing an invalid absolute row.
                    this.pending_restore=Some(this.get_scroll_offset());
                    this.restore_layout_frames=0;
                    this.route_query=query;
                    this.refresh_visible(None,false,cx);
                } else if nav.read(cx).route_title(scope)!=Some(this.album.title.0.as_ref())
                    || nav.read(cx).route_suggestions(scope)!=this.route_suggestions.as_slice(){
                    this.publish_route_metadata(cx);
                }
            }).detach();
            let scan_state = cx.global::<Models>().scan_state.clone();
            cx.observe(&scan_state, |this: &mut Self, e, cx| {
                if e.read(cx).is_complete_with_changes() {
                    this.reload(cx, None);
                }
            })
            .detach();

            this
        })
    }

    /// 导航历史用的滚动记忆：尚未完成恢复前保留待恢复偏移，避免覆盖保存值。
    pub(super) fn get_scroll_offset(&self) -> f32 {
        self.pending_restore.unwrap_or_else(|| {
            let logical = self.list_state.logical_scroll_top();
            layout::encode_scroll_anchor(logical.item_ix, logical.offset_in_item.into())
        })
    }

    /// 滚动历史的键（抹掉「跳转到曲目」分量，见 `library::scroll_storage_key`）。
    pub(super) fn scroll_storage_key(&self) -> super::ViewSwitchMessage {
        super::ViewSwitchMessage::Release(self.album.id, None)
    }

    pub(super) fn collection_artwork(&self)->CurrentArtwork{self.collection_artwork.clone()}
    pub(super) fn set_collection_fallback(&mut self,artwork:CurrentArtwork,cx:&mut Context<Self>){
        self.collection_fallback=Some(artwork);cx.notify();
    }
    pub(super) fn set_collection_morph(&mut self,active:bool,cx:&mut Context<Self>){
        if self.collection_morph!=active {self.collection_morph=active;cx.notify();}
    }

    /// Current page-space target sampled from the real prepainted cover. In a
    /// narrow scrolled list the cover may be absent; never fly toward a
    /// guessed rectangle or reveal duplicate textures.
    pub(super) fn collection_target(&self)->Option<super::collection_morph::Geometry>{
        use super::collection_morph::{Frame,measured_target};
        let page=self.collection_page_probe.get()?;
        let (w,h)=self.measured_size?;
        let m=compute_album_window_layout(w,h);
        let surface=Frame::new(m.window_x,m.window_y,m.window_width,m.window_height,m.window_radius);
        measured_target(page,(w,h),surface,self.collection_cover_probe.get()?)
    }

    fn apply_measured_size(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.pending_measured_size.set(None);
        if !size_changed(self.measured_size, width, height) {
            return;
        }
        self.measured_size = Some((width, height));
        if self.pending_restore.is_some() {
            self.restore_layout_frames = 0;
        }
        let window_layout = compute_album_window_layout(width, height);
        let next_table = compute_release_table_layout(window_layout.list_width);
        self.table_layout.update(cx, |slot, cx| {
            if *slot != next_table {
                *slot = next_table;
                cx.notify();
            }
        });
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>, target_track_id: Option<i64>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        let album_id = self.album.id;
        let pool = cx.global::<Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let loaded = meliora_core::RUNTIME
                .spawn(async move {
                    let album = db::get_album_by_id(&pool, album_id)
                        .await
                        .inspect_err(
                            |err| tracing::warn!(error = %err, "album header query failed"),
                        )
                        .ok();
                    let tracks = db::list_tracks_in_album(&pool, album_id)
                        .await
                        .unwrap_or_else(|err| {
                            tracing::warn!(error = %err, "album tracks query failed");
                            Arc::new(Vec::new())
                        });
                    (album, tracks)
                })
                .await
                .inspect_err(|err| tracing::warn!(error = ?err, "album reload task failed"))
                .unwrap_or((None, Arc::new(Vec::new())));

            let _ = this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                let (album, tracks) = loaded;
                this.apply_loaded(album, tracks, target_track_id, cx);
            });
        })
        .detach();
    }

    fn apply_loaded(
        &mut self,
        album: Option<Arc<Album>>,
        tracks: Arc<Vec<Track>>,
        target_track_id: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.loaded = true;
        if self.pending_restore.is_some() {
            self.restore_layout_frames = 0;
        }
        let prev_title = self.album.title.clone();
        let prev_artist_name = self.artist_name.clone();
        let prev_vinyl_numbering = self.album.vinyl_numbering;

        if let Some(album) = album {
            self.artist_name = album.artist_display_override.clone();
            self.release_info = match (&album.label, &album.catalog_number) {
                (Some(label), Some(catalog_number)) => Some(format!(
                    "{} • {}",
                    label.0.as_str(),
                    catalog_number.0.as_str()
                )),
                (Some(label), None) => Some(label.0.to_string()),
                (None, Some(catalog_number)) => Some(catalog_number.0.to_string()),
                (None, None) => None,
            }
            .filter(|info| !info.is_empty())
            .map(SharedString::from);
            self.release_date_utc = album.release_date.as_ref().and_then(|date| {
                chrono::NaiveDate::parse_from_str(date.0.as_str(), "%Y-%m-%d")
                    .ok()
                    .map(|nd| {
                        chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(
                            nd.and_hms_opt(0, 0, 0).expect("date has zero time"),
                            chrono::Utc,
                        )
                    })
            });
            self.album = album;
        }

        self.track_ids = tracks.iter().map(|track| track.id).collect();
        self.all_tracks=tracks.clone();
        self.all_tracks_available=Arc::new(tracks.iter().map(|track|is_track_available_snapshot(cx,track)).collect());
        let album=self.album.title.0.to_string();
        let artist=self.artist_name.as_ref().map(|a|a.0.to_string()).unwrap_or_default();
        self.route_index=release_filter_index(&tracks,&album,&artist);
        let scope=super::ViewSwitchMessage::Release(self.album.id,None);
        self.route_query=cx.global::<Models>().switcher_model.read(cx).route_filter(scope).to_owned();
        self.refresh_visible(target_track_id,
            prev_title!=self.album.title||prev_artist_name!=self.artist_name||prev_vinyl_numbering!=self.album.vinyl_numbering,cx);

        self.collection_summary = format_collection_summary(
            tracks.len() as i64,
            tracks.iter().map(|track| track.duration).sum(),
        );
        let track_count_label = trn!(
            "LF_RELEASE_TRACK_COUNT",
            "{{count}} track",
            "{{count}} tracks",
            count = tracks.len() as i64
        );
        let year = extract_album_year(self.album.release_date.as_ref().map(|d| d.0.as_str()));
        self.year_and_tracks =
            SharedString::from(format_album_year_and_tracks(year, &track_count_label));

        self.has_available_tracks = self.all_tracks_available.iter().any(|&a| a);
        self.current_track_in_album = self.compute_current_track_in_album(cx);
        cx.notify();
    }

    fn publish_route_metadata(&self,cx:&mut Context<Self>) {
        let scope=super::ViewSwitchMessage::Release(self.album.id,None);
        let nav=cx.global::<Models>().switcher_model.clone();
        let title=self.album.title.0.to_string();
        let query=self.route_query.clone();
        let suggestions=self.route_suggestions.clone();
        cx.defer(move|cx|nav.update(cx,|nav,cx|{
            let changed=nav.set_route_title(scope,title);
            let suggested=nav.set_route_suggestions(scope,&query,suggestions);
            if changed||suggested{cx.notify();}
        }));
    }

    fn refresh_visible(&mut self,target_track_id:Option<i64>,force:bool,cx:&mut Context<Self>){
        let (tracks,available,suggestions)=if self.route_query.is_empty(){
            (self.all_tracks.clone(),self.all_tracks_available.clone(),Vec::new())
        }else{
            let ordered=(0..self.all_tracks.len()).collect::<Vec<_>>();
            let (selected,suggestions)=self.route_index.select(&ordered,
                |i|self.all_tracks.get(*i).map(|t|t.id),&self.route_query);
            (Arc::new(selected.iter().map(|i|self.all_tracks[*i].clone()).collect()),
                Arc::new(selected.iter().map(|i|self.all_tracks_available[*i]).collect()),suggestions)
        };
        if force||self.tracks!=tracks||self.tracks_available!=available {
            self.tracks=tracks.clone();self.tracks_available=available;
            self.track_listing=Arc::new(TrackListing::new(tracks.clone(),self.album.title.0.clone(),
                self.artist_name.clone(),self.album.vinyl_numbering,self.selection.clone(),
                self.focus_handle.clone(),self.table_layout.clone()));
            self.row_views.update(cx,|views,_|views.clear());
            self.render_counter.update(cx,|n,_|*n=0);
            self.list_state.reset_with_uniform_height(release_list_item_count(tracks.len()),px(ROW_HEIGHT_HINT_PX));
        }
        if let Some(target)=target_track_id {
            self.pending_scroll=tracks.iter().position(|t|t.id==target&&is_track_available_snapshot(cx,t));
            if self.pending_scroll.is_some(){
                self.selection.update(cx,|sel,cx|{
                    if sel.select_single(target) {
                        cx.notify();
                    }
                });
            }
        }else{self.pending_scroll=None;}
        let ordered: Vec<i64> = tracks.iter().map(|t| t.id).collect();
        self.selection.update(cx, |sel, cx| {
            if sel.retain_visible(&ordered) {
                cx.notify();
            }
        });
        self.route_suggestions=suggestions;
        self.publish_route_metadata(cx);
        cx.notify();
    }

    fn compute_current_track_in_album(&self, cx: &App) -> bool {
        cx.global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .map(|current| current.get_path().as_path())
            .is_some_and(|current| {
                self.all_tracks
                    .iter()
                    .zip(self.all_tracks_available.iter())
                    .any(|(track, &available)| available && current == track.location.as_path())
            })
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ordered: Vec<i64> = self.tracks.iter().map(|track| track.id).collect();
        let mods = ev.keystroke.modifiers;
        let ctrl = is_primary_modifier(mods.control, mods.platform);
        let shift = mods.shift;
        let alt = mods.alt;

        if ctrl && !shift && !alt && ev.keystroke.key.eq_ignore_ascii_case("a") {
            self.selection.update(cx, |sel, cx| {
                if sel.select_all(&ordered) {
                    cx.notify();
                }
            });
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        if ev.keystroke.key == "escape" && !mods.modified() {
            let cleared = self.selection.update(cx, |sel, cx| {
                let c = sel.clear();
                if c {
                    cx.notify();
                }
                c
            });
            if cleared {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }

        let current = self.selection.read(cx).focus_index(&ordered);
        let viewport_h: f32 = self.scroll_handle.bounds().size.height.into();
        let row_height = self.table_layout.read(cx).row_height;

        let Some(action) = resolve_song_nav_action(
            &ev.keystroke.key,
            ctrl || alt,
            current,
            self.tracks.len(),
            viewport_h,
            row_height,
        ) else {
            return;
        };

        // The backdrop is a pointer-only dismiss surface. Enter belongs to
        // the selected song, not GPUI's synthetic Keyboard ClickEvent.
        window.prevent_default();
        cx.stop_propagation();
        match action {
            SongNavAction::MoveTo(next_idx) => {
                if self.tracks.get(next_idx).is_some() {
                    self.selection.update(cx, |sel, cx| {
                        if sel.navigate(next_idx, shift, &ordered) {
                            cx.notify();
                        }
                    });
                    self.list_state
                        .scroll_to_reveal_item(track_list_index(next_idx));
                }
            }
            SongNavAction::ActivateSelected => {
                if !shift
                    && let Some(idx) = current
                    && let Some(track) = self.tracks.get(idx)
                    && self.tracks_available.get(idx).copied().unwrap_or(false)
                {
                    play_from_track_listing(cx, track, None, Some(self.tracks.clone()));
                }
            }
        }
    }

    fn render_footer(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .text_size(px(layout::META_FONT_SIZE))
            .line_height(px(layout::META_LINE_HEIGHT))
            .px(px(10.0))
            .pt(px(14.0))
            .pb(px(listenfree_panel::TRACK_LIST_BOTTOM_CLEARANCE))
            .text_color(rgb(layout::META_COLOR_RGB))
            .when(!self.tracks.is_empty(), |this| {
                this.child(div().child(self.collection_summary.clone()))
            })
            .when_some(self.release_info.clone(), |this, release_info| {
                this.child(div().child(release_info))
            })
            .when_some(
                self.album.date_precision,
                |this, precision| match precision {
                    DATE_PRECISION_FULL_DATE | DATE_PRECISION_YEAR_MONTH => {
                        if let Some(utc) = self.release_date_utc {
                            this.child(if precision == DATE_PRECISION_FULL_DATE {
                                tr!(
                                    "RELEASED_DATE",
                                    "Released {{date}}",
                                    date:date("YMD", length="long")=utc
                                )
                            } else {
                                tr!(
                                    "RELEASED_DATE",
                                    date:date("YM", length="long")=utc
                                )
                            })
                        } else {
                            this
                        }
                    }
                    DATE_PRECISION_YEAR => {
                        let year = self
                            .album
                            .release_date
                            .as_ref()
                            .and_then(|date| date.0.get(..4));
                        match year {
                            Some(year) => {
                                this.child(tr!("RELEASED_YEAR", "Released {{year}}", year = year))
                            }
                            None => this,
                        }
                    }
                    _ => this,
                },
            )
            .when_some(self.album.isrc.as_ref(), |this, isrc| {
                this.child(div().child(isrc.clone()))
            })
    }

    fn build_meta_props(
        &self,
        window_metrics: &layout::AlbumWindowLayout,
        is_playing: bool,
    ) -> AlbumMetaProps {
        let fallback_title = tr!("UNKNOWN_ALBUM");
        let title_str = resolve_album_title(
            self.loaded,
            self.album.title.0.as_ref(),
            fallback_title.as_ref(),
        );
        let artist_name = self
            .artist_name
            .as_ref()
            .filter(|a| !a.0.trim().is_empty())
            .map(|a| a.0.clone());
        let action_state = resolve_release_action_state(
            self.has_available_tracks,
            self.current_track_in_album,
            is_playing,
            self.all_tracks.len(),
        );

        AlbumMetaProps {
            album_id: self.album.id,
            title: SharedString::from(title_str.to_owned()),
            artist_name,
            year_and_tracks: self.year_and_tracks.clone(),
            cover_size: window_metrics.cover_size,
            cover_radius: window_metrics.cover_radius,
            cover_glyph_size: window_metrics.cover_glyph_size,
            action_state,
            favorite_host:self.favorite_host.clone(),
            tracks: self.all_tracks.clone(),
            track_ids: self.track_ids.clone(),
            side_by_side_narrow: window_metrics.mode == AlbumWindowMode::StackedNarrow
                && window_metrics.narrow_header_side_by_side,
            hide_cover:self.collection_morph,
            cover_probe:self.collection_cover_probe.clone(),
            cover_capture:self.collection_artwork.clone(),
            cover_fallback:self.collection_fallback.clone(),
        }
    }

    fn schedule_scroll_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_frame_scheduled {
            return;
        }

        self.scroll_frame_scheduled = true;
        cx.on_next_frame(window, |this, window, cx| {
            this.scroll_frame_scheduled = false;
            let reduced_motion = reduced_motion_enabled(cx);
            this.advance_scroll_animation(window, cx, reduced_motion);
        });
    }

    fn advance_scroll_animation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        reduced_motion: bool,
    ) {
        if self.loaded
            && let Some(y) = self.pending_restore
        {
            let viewport = self.scroll_handle.bounds();
            if self.measured_size.is_some() && viewport.size.height > px(0.0) {
                // A loaded placeholder can still have the old fallback bounds
                // and unmeasured list heights. Let the actual measured panel
                // settle before restoring, then repaint after changing offset.
                if self.restore_layout_frames < 2 {
                    self.restore_layout_frames += 1;
                    self.schedule_scroll_frame(window, cx);
                    cx.notify();
                } else {
                    if let Some((item_ix, offset)) =
                        layout::decode_scroll_anchor(y, release_list_item_count(self.tracks.len()))
                    {
                        self.list_state.scroll_to(ListOffset {
                            item_ix,
                            offset_in_item: px(offset),
                        });
                    } else {
                        // Existing saved profiles contain negative pixel offsets.
                        let max_scroll: f32 = self.scroll_handle.max_offset().y.max(px(0.0)).into();
                        self.scroll_handle
                            .set_offset(point(px(0.0), px(y.clamp(-max_scroll, 0.0))));
                    }
                    self.pending_restore = None;
                    cx.notify();
                }
            } else {
                self.schedule_scroll_frame(window, cx);
            }
        }

        if let Some(pending_scroll) = self.pending_scroll {
            match self.compute_follow_target(pending_scroll) {
                FollowTarget::PendingLayout => {
                    self.schedule_scroll_frame(window, cx);
                    return;
                }
                FollowTarget::NoScrollNeeded => {
                    self.pending_scroll = None;
                }
                FollowTarget::Target(target_scroll_top) => {
                    self.scroll_follow.follow_to(
                        &self.scroll_handle,
                        target_scroll_top,
                        reduced_motion,
                    );
                    self.pending_scroll = None;
                }
            }
        }

        let changed = self
            .scroll_follow
            .advance_or_snap(&self.scroll_handle, reduced_motion);

        if self.scroll_follow.is_active() {
            self.schedule_scroll_frame(window, cx);
        }

        if changed {
            cx.notify();
        }
    }

    fn compute_follow_target(&self, track_index: usize) -> FollowTarget {
        let viewport = self.scroll_handle.bounds();
        if viewport.size.height <= px(0.0) {
            return FollowTarget::PendingLayout;
        }

        let list_ix = track_list_index(track_index);
        let Some(item_bounds) = self.list_state.bounds_for_item(list_ix) else {
            self.list_state.scroll_to_reveal_item(list_ix);
            return FollowTarget::PendingLayout;
        };

        let max_scroll_top = self.scroll_handle.max_offset().y.max(px(0.0));
        let raw_offset_y = viewport.origin.y - item_bounds.origin.y;
        let target_scroll_top = (-raw_offset_y).max(px(0.0)).min(max_scroll_top);
        let current_scroll_top = -self.scroll_handle.offset().y;

        if (target_scroll_top - current_scroll_top).abs() <= px(0.1) {
            FollowTarget::NoScrollNeeded
        } else {
            FollowTarget::Target(target_scroll_top)
        }
    }
}

#[derive(Clone, Copy)]
enum FollowTarget {
    PendingLayout,
    NoScrollNeeded,
    Target(Pixels),
}

fn is_dark_theme(theme: &crate::ui::theme::Theme) -> bool {
    let bg = theme.background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

impl Render for ReleaseView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.collection_cover_probe.set(None);
        let settings = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx);
        let reduced_motion = settings.interface.reduced_motion;
        let chinese=settings.interface.language.is_empty()||settings.interface.language.starts_with("zh");
        if self.pending_scroll.is_some()
            || (self.loaded && self.pending_restore.is_some())
            || self.scroll_follow.is_active()
        {
            if reduced_motion {
                self.advance_scroll_animation(window, cx, reduced_motion);
            } else {
                self.schedule_scroll_frame(window, cx);
            }
        }

        let (page_w, page_h) = self
            .measured_size
            .unwrap_or((layout::FALLBACK_PAGE_WIDTH, layout::FALLBACK_PAGE_HEIGHT));
        let window_metrics = compute_album_window_layout(page_w, page_h);
        let table_metrics = *self.table_layout.read(cx);
        let theme = cx.global::<crate::ui::theme::Theme>();
        let dark = is_dark_theme(theme);
        let colors = layout::album_window_colors(dark);
        let is_playing =
            cx.global::<PlaybackInfo>().playback_state.read(cx) == &PlaybackState::Playing;

        let list_state = self.list_state.clone();
        let this_entity = cx.entity();
        let row_views = self.row_views.clone();
        let render_counter = self.render_counter.clone();
        let listing = self.track_listing.clone();
        let footer_ix = release_list_item_count(self.track_listing.tracks.len()) - 1;
        let show_footer = !self.tracks.is_empty()
            || self.release_info.is_some()
            || self.album.release_date.is_some()
            || self.album.isrc.is_some();
        let show_empty_hint = self.loaded && self.tracks.is_empty();
        let empty_label:SharedString=if !self.route_query.is_empty() {
            (if chinese{"未找到相关歌曲"}else{"No matching songs"}).into()
        }else{tr!("LIKE_UNAVAILABLE").into()};
        let is_narrow = window_metrics.mode == AlbumWindowMode::StackedNarrow;
        let prune_gate = Cell::new(false);

        let list_element = list(list_state, move |idx, window, cx| {
            if prune_gate.replace(true) {
                render_counter.update(cx, |m, _| *m = idx);
            } else {
                prune_views(&row_views, &render_counter, idx, cx);
            }
            if idx == 0 {
                if is_narrow {
                    let (meta_props, tbl_metrics) = {
                        let this = this_entity.read(cx);
                        let is_playing = cx.global::<PlaybackInfo>().playback_state.read(cx)
                            == &PlaybackState::Playing;
                        (
                            this.build_meta_props(&window_metrics, is_playing),
                            *this.table_layout.read(cx),
                        )
                    };
                    return div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(layout::LEFT_COLUMN_SPACING))
                        .pt(px(4.0))
                        .child(render_album_meta_column(meta_props, window, cx))
                        .child(render_release_table_header(&tbl_metrics))
                        .into_any_element();
                }
                return div().into_any_element();
            }
            if idx == footer_ix {
                return if show_footer {
                    this_entity.read(cx).render_footer().into_any_element()
                } else {
                    listenfree_panel::render_track_list_bottom_clearance()
                };
            }
            let track_ix = idx - 1;
            create_or_retrieve_view(&row_views, idx, |cx| listing.build_row(track_ix, cx), cx)
                .into_any_element()
        })
        .w_full()
        .h_full();

        let view_weak = cx.entity().downgrade();
        let pending_size = self.pending_measured_size.clone();
        let prev_size = self.measured_size;
        let page_probe=self.collection_page_probe.clone();
        let bounds_probe = div().absolute().inset_0().child(
            canvas(
                move |bounds, _, _| {
                    let page=super::collection_morph::Frame::from_bounds(bounds,0.);
                    page_probe.set(page.valid().then_some(page));
                    let width: f32 = bounds.size.width.into();
                    let height: f32 = bounds.size.height.into();
                    (width, height)
                },
                move |_, (width, height), _, cx| {
                    if !size_changed(prev_size, width, height) {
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

        let weak_toggle = cx.entity().downgrade();
        let weak_close = cx.entity().downgrade();
        let menu_trigger = render_album_menu_trigger(
            &window_metrics,
            self.menu_open,
            self.album.clone(),
            move |cx| {
                weak_toggle
                    .update(cx, |this, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })
                    .ok();
            },
            Rc::new(move |cx| {
                weak_close.update(cx, |this, cx| this.close_menu(cx)).ok();
            }),
        );
        let close_button = render_close_button(&window_metrics, self.selection.clone());

        let mut panel_children: Vec<AnyElement> = Vec::with_capacity(4);
        if is_narrow {
            panel_children.push(
                div()
                    .id("release-view")
                    .absolute()
                    .left(px(window_metrics.list_x))
                    .top(px(window_metrics.list_y))
                    .w(px(window_metrics.list_width))
                    .h(px(window_metrics.list_height))
                    .overflow_hidden()
                    .child(list_element)
                    .when(show_empty_hint, |this| {
                        this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom(px(24.0))
                                .flex()
                                .justify_center()
                                .text_size(px(layout::META_FONT_SIZE))
                                .text_color(rgb(layout::ROW_MUTED_TEXT_RGB))
                                .child(empty_label.clone()),
                        )
                    })
                    .child(
                        floating_scrollbar("release_scrollbar", self.scroll_handle.clone())
                            .right(px(2.0)),
                    )
                    .into_any_element(),
            );
        } else {
            let meta_props = self.build_meta_props(&window_metrics, is_playing);
            let meta_column = render_album_meta_column(meta_props, window, cx);
            let left_max_h = (window_metrics.window_height
                - layout::LEFT_COLUMN_Y
                - layout::LEFT_COLUMN_BOTTOM_PADDING)
                .max(0.0);

            panel_children.push(
                div()
                    .id("release-meta-column")
                    .absolute()
                    .left(px(window_metrics.cover_x))
                    .top(px(window_metrics.cover_y))
                    .w(px(window_metrics.cover_size))
                    .max_h(px(left_max_h))
                    .overflow_y_scroll()
                    .child(meta_column)
                    .into_any_element(),
            );
            panel_children.push(
                div()
                    .id("release-track-list-panel")
                    .absolute()
                    .left(px(window_metrics.list_x))
                    .top(px(window_metrics.list_y))
                    .w(px(window_metrics.list_width))
                    .h(px(window_metrics.list_height))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(render_release_table_header(&table_metrics))
                    .child(
                        div()
                            .id("release-view")
                            .relative()
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .overflow_hidden()
                            .child(list_element)
                            .when(show_empty_hint, |this| {
                                this.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(layout::META_FONT_SIZE))
                                        .text_color(rgb(layout::ROW_MUTED_TEXT_RGB))
                                        .child(empty_label.clone()),
                                )
                            })
                            .child(
                                floating_scrollbar("release_scrollbar", self.scroll_handle.clone())
                                    .right(px(4.0)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        panel_children.push(menu_trigger);
        panel_children.push(close_button);

        let selection_for_backdrop = self.selection.clone();
        let focus_for_backdrop = self.focus_handle.clone();
        div()
            .image_cache(meliora_cache(("release", self.album.id as u64), 100))
            .id("release-backdrop")
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus_handle.contains_focused(window, cx) {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_action(cx.listener(|this, _: &EscapeBack, _, cx| {
                let cleared = this.selection.update(cx, |sel, cx| {
                    let c = sel.clear();
                    if c {
                        cx.notify();
                    }
                    c
                });
                if cleared {
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .occlude()
            .when(!self.collection_morph, |d|d.bg(rgba(colors.scrim_rgba)))
            .on_click(move |event, window, cx| {
                if !matches!(event, ClickEvent::Keyboard(_)) {
                    selection_for_backdrop.update(cx, |sel, cx| {
                        if sel.clear() {
                            cx.notify();
                        }
                    });
                    focus_for_backdrop.focus(window, cx);
                    window.dispatch_action(Box::new(EscapeBack), cx);
                }
            })
            .child(bounds_probe)
            .child(render_album_window_surface(
                &window_metrics,
                dark,
                !self.collection_morph,
                panel_children,
            ))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    // 不用 `use super::*`：顶层 `use gpui::*` 会把 gpui re-export 的 `test`
    // 属性宏（gpui.rs 经 gpui_macros 无条件再导出）一起带进来，`#[test]` 就
    // 解析成它而不是 builtin，同步测试函数展开即递归爆栈。
    use super::{Track, release_list_item_count, track_is_group_start, track_list_index};
    use meliora_library::types::DBString;

    fn track(id: i64, track_number: Option<i32>, disc_number: Option<i32>) -> Track {
        Track {
            id,
            title: DBString::from(""),
            album_id: None,
            track_number,
            disc_number,
            duration: 0,
            location: PathBuf::from(format!("/library/{id}.flac")),
            artist_names: None,
            disc_subtitle: None,
        }
    }

    #[test]
    fn group_start_invariants() {
        // 专辑首曲恒为组头，即使曲号/碟号都缺；无碟号的后续曲目不触发
        let tracks = vec![track(1, None, None), track(2, None, None)];
        assert!(track_is_group_start(&tracks, 0));
        assert!(!track_is_group_start(&tracks, 1));

        // 每张碟的 1 号轨触发——同碟畸形重复的 1 号轨也触发（与旧内联判定一致）
        let tracks = vec![
            track(1, Some(1), Some(1)),
            track(2, Some(2), Some(1)),
            track(3, Some(1), Some(1)),
        ];
        assert!(track_is_group_start(&tracks, 2));

        // 碟号变化处触发，碟内推进不触发
        let tracks = vec![
            track(1, Some(9), Some(1)),
            track(2, Some(10), Some(1)),
            track(3, Some(1), Some(2)),
            track(4, Some(2), Some(2)),
        ];
        assert!(!track_is_group_start(&tracks, 1));
        assert!(track_is_group_start(&tracks, 2));
        assert!(!track_is_group_start(&tracks, 3));
    }

    #[test]
    fn list_item_mapping_invariants() {
        // 条目映射不变量：头部=0、曲目 i 在条目 i+1、页脚=n+1，总数 = n + 2。
        // 空专辑（含占位期）恒为 2 条——头部在后台加载落地前必须可见。
        assert_eq!(release_list_item_count(0), 2);
        let n = 69;
        assert_eq!(release_list_item_count(n), n + 2);
        assert_eq!(track_list_index(0), 1);
        assert_eq!(track_list_index(n - 1), n);
        // 页脚紧跟最后一曲且是最后一个条目
        assert_eq!(track_list_index(n - 1) + 1, release_list_item_count(n) - 1);
    }
    #[test]
    fn album_detail_filter_keeps_disc_order_and_original_playback_row_identity(){
        let mut a=track(4,Some(2),Some(1));
        a.title=DBString::from("Étoile");
        a.artist_names=Some(DBString::from("合成歌手"));
        let mut b=track(7,Some(1),Some(2));
        b.title=DBString::from("Other");
        let mut c=track(2,Some(3),Some(2));
        c.title=DBString::from("Étoile");
        let rows=vec![a,b,c];
        let idx=super::release_filter_index(&rows,"Synthetic Album","Fallback Artist");
        let (selected,suggestions)=idx.select(&[0usize,1,2],|i|Some(rows[*i].id),"ÉTOILE");
        assert_eq!(selected,vec![0,2]);assert_eq!(suggestions,vec!["Étoile".to_owned()]);
        assert_eq!(idx.select(&[0usize,1,2],|i|Some(rows[*i].id),"Fallback Artist").0,vec![1,2]);
        assert_eq!(idx.select(&[0usize,1,2],|i|Some(rows[*i].id),"étoile 合成歌手").0,vec![0]);
        assert!(idx.select(&[0usize,1,2],|i|Some(rows[*i].id),"unmatched").0.is_empty());
        assert_eq!(rows.iter().map(|t|t.id).collect::<Vec<_>>(),vec![4,7,2]); // full album actions remain unchanged
    }

}
