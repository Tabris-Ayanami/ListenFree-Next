#[cfg(feature = "kugou")]
use crate::ui::kugou::{
    KugouTrackInfo, like_track as kugou_like_track, online_track_is_liked,
    online_track_matching_path, unlike_track as kugou_unlike_track,
};
use crate::ui::{
    components::{
        context::context,
        icons::{STAR, STAR_FILLED, icon},
        managed_image::{CurrentArtwork, ManagedImageKey, managed_image},
        tooltip::build_tooltip,
    },
    design::ICON_SM,
    library::context_menus::{
        info_section::InfoSectionContextMenu, navigate_to_track_album_and_reveal,
        navigate_to_track_artist,
    },
    models::{
        CurrentTrack, HasLikedState, LIKED_SONGS_PLAYLIST_ID, Models, PlaybackInfo,
        subscribe_liked_updates, toggle_like,
    },
    queue_metadata,
    theme::Theme,
    util::sample_rate_badge_text,
};
use cntp_i18n::tr;
use gpui::{InteractiveElement, prelude::FluentBuilder, *};
use meliora_core::sync::RecoveredRwLock;
use meliora_library::types::Track;
use meliora_playback::{queue::QueueItemUIData, thread::PlaybackState};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc};

use super::observe_notify;

/// 返回收藏按钮文案；保留 `LIKE` / `UNLIKE` 的单一定义，供 `SecondaryControls` 复用。
pub(super) fn like_action_label(is_liked: bool) -> SharedString {
    if is_liked {
        tr!("UNLIKE", "Unlike").into()
    } else {
        tr!("LIKE", "Like").into()
    }
}

/// 当前正在播放的在线曲目（若有）：用运行中的流 URL 经逐音源的注册表反查回它的来源。
#[cfg(feature = "kugou")]
#[derive(Clone, Debug, PartialEq)]
enum OnlinePlayingTrack {
    Kugou(KugouTrackInfo),
}

#[cfg(feature = "kugou")]
impl OnlinePlayingTrack {
    /// 跨异步回调判断"还是同一首曲目"所用的身份键：酷狗 hash。
    fn identity(&self) -> String {
        match self {
            OnlinePlayingTrack::Kugou(track) => format!("kugou:{}", track.hash),
        }
    }

    fn matches_identity(&self, identity: &str) -> bool {
        self.identity() == identity
    }
}

pub struct InfoSection {
    track_name: Option<SharedString>,
    artist_name: Option<SharedString>,
    album_name: Option<SharedString>,
    playback_info: PlaybackInfo,
    is_hovering_art: bool,
    current_track_path: Option<PathBuf>,
    current_library_track: Option<Rc<Track>>,
    can_navigate_to_album: bool,
    can_navigate_to_artist: bool,
    image_element_key: u64,
    current_artwork: CurrentArtwork,
    is_liked: Option<i64>,
    /// 每次切歌递增；后台的音乐库解析只有在代号仍然匹配时才落地，所以快速切换
    /// 永远不会应用过期结果。
    library_resolve_generation: usize,
    #[cfg(feature = "kugou")]
    online_track: Option<OnlinePlayingTrack>,
    #[cfg(feature = "kugou")]
    is_online_liked: bool,
    queue_item_data: Option<Entity<Option<QueueItemUIData>>>,
    queue_artwork_path: Option<PathBuf>,
    queue_item_subscription: Option<Subscription>,
    island_cover_radius: Rc<Cell<f32>>,
    island_disc_angle: Rc<Cell<Option<f32>>>,
    island_dynamic_cover: Entity<crate::ui::immersive::dynamic_cover::IslandDynamicCoverView>,
}

impl HasLikedState for InfoSection {
    fn is_liked(&self) -> Option<i64> {
        self.is_liked
    }
    fn set_liked(&mut self, item_id: Option<i64>) {
        self.is_liked = item_id;
    }
}

impl InfoSection {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let metadata_model = cx.global::<Models>().metadata.clone();
            let playback_info = cx.global::<PlaybackInfo>().clone();
            let current_track_model = playback_info.current_track.clone();
            let queue_model = cx.global::<Models>().queue.clone();
            let immersive_model = cx.global::<Models>().immersive.clone();
            let island_cover_radius = Rc::new(Cell::new(10.0f32));
            let island_disc_angle = Rc::new(Cell::new(None));
            let island_dynamic_cover =
                crate::ui::immersive::dynamic_cover::IslandDynamicCoverView::new(
                    island_cover_radius.clone(),
                    island_disc_angle.clone(),
                    cx,
                );

            observe_notify(cx, &playback_info.playback_state);
            observe_notify(cx, &immersive_model);

            if let Some(hub) = crate::ui::immersive::dynamic_cover::hub(cx) {
                observe_notify(cx, &hub);
            } else {
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |_, cx| {
                        if let Some(hub) = crate::ui::immersive::dynamic_cover::hub(cx) {
                            observe_notify(cx, &hub);
                            cx.notify();
                        }
                    });
                });
            }

            cx.observe(&metadata_model, |this: &mut Self, m, cx| {
                this.update_track_metadata(m.read(cx));
                cx.notify();
            })
            .detach();

            // SongChanged 先于 QueuePositionChanged 广播，所以在队列位置跟上这次切歌
            // 之后要重新解析一次
            cx.observe(&queue_model, |this: &mut Self, _, cx| {
                this.resolve_queue_item_metadata(cx);
            })
            .detach();

            cx.observe(
                &current_track_model,
                |this: &mut Self, current_track, cx| {
                    let current_track = current_track.read(cx).clone();
                    this.update_current_track_state(current_track.as_ref(), cx);
                    #[cfg(feature = "kugou")]
                    this.detect_online_track();
                    #[cfg(feature = "kugou")]
                    this.schedule_online_liked_query(cx);
                    this.resolve_queue_item_metadata(cx);
                    cx.notify();
                },
            )
            .detach();

            let initial_current_track = current_track_model.read(cx).clone();
            let current_track_path = initial_current_track
                .as_ref()
                .map(|track| track.get_path().clone());
            let initial_metadata = metadata_model.read(cx).clone();

            #[cfg(feature="online_sources")]
            {
                let catalog_likes=crate::ui::library::mixed_catalog::likes_host(cx);
                cx.observe(&catalog_likes,|_,_,cx|cx.notify()).detach();
            }
            subscribe_liked_updates(cx, |this: &Self| {
                this.current_library_track.as_ref().map(|t| t.id)
            });

            let mut info_section = Self {
                artist_name: None,
                track_name: None,
                album_name: None,
                playback_info,
                is_hovering_art: false,
                current_track_path,
                // 由音乐库派生的状态（曲目行、艺术家可否导航、喜欢状态）在下方线程外
                // 解析；本区一开始只用已经知道的数据。
                current_library_track: None,
                can_navigate_to_album: false,
                can_navigate_to_artist: false,
                image_element_key: 0,
                current_artwork: CurrentArtwork::default(),
                is_liked: None,
                library_resolve_generation: 0,
                #[cfg(feature = "kugou")]
                online_track: None,
                #[cfg(feature = "kugou")]
                is_online_liked: false,
                queue_item_data: None,
                queue_artwork_path: None,
                queue_item_subscription: None,
                island_cover_radius,
                island_disc_angle,
                island_dynamic_cover,
            };
            info_section.current_artwork
                .set_track(info_section.current_track_path.as_deref());
            info_section.update_track_metadata(&initial_metadata);
            #[cfg(feature = "kugou")]
            info_section.detect_online_track();
            #[cfg(feature = "kugou")]
            info_section.schedule_online_liked_query(cx);
            info_section.resolve_queue_item_metadata(cx);
            info_section.spawn_library_resolve(cx);

            info_section
        })
    }

    /// 用流元数据覆写展示名。只取流真正提供的值：在线文件可能带标签（或只有封面 /
    /// ReplayGain 帧）却没有可用的标题/艺术家，为那种情形抹掉由队列条目得出的名字，
    /// 会让播放栏一直显示 "Unknown Track" 直到下次切歌。
    fn update_track_metadata(&mut self, metadata: &meliora_core::media::metadata::Metadata) {
        if let Some(name) = metadata.name.clone() {
            self.track_name = Some(SharedString::from(name));
        }
        if let Some(artist) = metadata
            .artist
            .clone()
            .or_else(|| metadata.album_artist.clone())
        {
            self.artist_name = Some(SharedString::from(artist));
        }
        if let Some(album) = metadata.album.clone().filter(|a| !a.trim().is_empty()) {
            self.album_name = Some(SharedString::from(album));
        }
    }

    /// 只在本区没有名字的地方采用队列条目的展示名：已由流元数据提供的名字不得被覆盖。
    fn fill_missing_names(&mut self, data: QueueItemUIData) {
        if self.track_name.is_none() {
            self.track_name = data.name;
        }
        if self.artist_name.is_none() {
            self.artist_name = data.artist_name;
        }
    }

    /// 把队列条目的订阅重新接到当前队列位置上的那个条目，并采用它已持有的展示数据。
    fn resolve_queue_item_metadata(&mut self, cx: &mut Context<Self>) {
        // drop 会取消订阅；detach 则让整个会话期间旧队列条目实体上仍挂着一个活跃
        // 观察者（还让它继续触发）。
        drop(self.queue_item_subscription.take());
        self.queue_item_data = None;
        self.queue_artwork_path = None;

        let queue = cx.global::<Models>().queue.read(cx);
        let position = queue.position;
        let item = queue.data.read_recovered().get(position).cloned();

        let Some(item) = item else { return };

        // 队列位置是"什么在播放"的唯一真相源；这里以 `current_track_path` 为准会让
        // 路径落后于队列时（例如会话恢复之后才刷新的在线 URL）封面必坏，出现队列条目
        // 有图而本区缩略图空白的状态。句柄来自 UI 侧的元数据旁表（P2-B 第 4 步）：
        // 同一 uid 恒解析到同一实体，而当前曲目的 uid 在队列里是活的，所以保留的句柄
        // 与下面的订阅都不可能过期。
        let data = queue_metadata::queue_ui_data(cx, &item);
        self.queue_item_data = Some(data.clone());
        self.queue_artwork_path = Some(item.get_path().clone());

        // SongChanged 先于 QueuePositionChanged 广播，所以这段可能在 UI 位置还指向
        // 上一首时运行。只从真正装着那首刚开始曲目的槽位填名字——从过期槽位填会把
        // 错误曲目的名字锁住（随后的"仅在缺失时填"策略又会挡住位置变化那次解析去纠正）。
        let slot_is_current = self
            .current_track_path
            .as_ref()
            .is_some_and(|path| path == item.get_path());

        let item_path = item.get_path().clone();
        let subscription = cx.observe(&data, move |this: &mut Self, data, cx| {
            let data = data.read(cx).clone();
            if let Some(data) = data
                && this
                    .current_track_path
                    .as_ref()
                    .is_some_and(|path| *path == item_path)
            {
                this.fill_missing_names(data);
                cx.notify();
            }
        });
        self.queue_item_subscription = Some(subscription);

        let data = data.read(cx).clone();
        if slot_is_current && let Some(data) = data {
            self.fill_missing_names(data);
            cx.notify();
        }
    }

    /// 把当前播放位置重新解析为在线（酷狗）曲目。在线曲目没有音乐库条目，所以
    /// `current_library_track` 保持 `None`；我们改为把运行中的流 URL 反查回它的曲目。
    #[cfg(feature = "kugou")]
    fn detect_online_track(&mut self) {
        let matched = self.current_track_path.as_ref().and_then(|path| {
            if !meliora_core::media::is_http_path(path) {
                return None;
            }
            if let Some(track) = online_track_matching_path(path) {
                return Some(OnlinePlayingTrack::Kugou(track));
            }
            None
        });
        if matched != self.online_track {
            if let Some(track) = &matched {
                tracing::info!(
                    identity = %track.identity(),
                    "info-section: online track detected for like button"
                );
            } else {
                tracing::debug!("info-section: no online track matched for like button");
            }
        }
        self.online_track = matched;
        self.is_online_liked = false;
    }

    /// 为"当前在线曲目是否已在其音源的喜欢列表里"发起一次后台查询，落地后再反映结果
    /// （这样本来就已喜欢的歌默认就把星标点亮）。
    #[cfg(feature = "kugou")]
    fn schedule_online_liked_query(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.online_track.clone() else {
            return;
        };
        let identity = track.identity();
        cx.spawn(async move |this, cx| {
            let liked = match &track {
                OnlinePlayingTrack::Kugou(track) => {
                    !track.hash.is_empty() && online_track_is_liked(&track.hash).await
                }
            };
            this.update(cx, |this, cx| {
                // 只有仍停在同一首曲目时才应用。
                if this
                    .online_track
                    .as_ref()
                    .is_some_and(|t| t.matches_identity(&identity))
                {
                    this.is_online_liked = liked;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 供右侧浮岛控件组（ListenFree 顺序：收藏/模式/队列/音量/收起）复用本区的喜欢状态，
    /// 避免重复查询数据库或丢失 subscribe_liked_updates 同步。返回 `(has_track, is_liked_filled)`。
    pub(crate) fn favorite_state(&self, cx: &App) -> (bool, bool) {
        if *self.playback_info.playback_state.read(cx) == PlaybackState::Stopped {
            return (false, false);
        }
        #[cfg(feature="online_sources")]
        if let Some(item)=crate::ui::library::mixed_catalog::current_catalog(cx){
            return (true,crate::ui::library::mixed_catalog::is_liked(item.provider.id(),&item.id,cx));
        }
        let track_id = self.current_library_track.as_ref().map(|t| t.id);
        #[cfg(feature = "kugou")]
        let is_liked_filled = (track_id.is_some() && self.is_liked.is_some())
            || (self.online_track.is_some() && self.is_online_liked);
        #[cfg(not(feature = "kugou"))]
        let is_liked_filled = track_id.is_some() && self.is_liked.is_some();
        #[cfg(feature = "kugou")]
        let has_track = track_id.is_some() || self.online_track.is_some();
        #[cfg(not(feature = "kugou"))]
        let has_track = track_id.is_some();
        (has_track, is_liked_filled)
    }

    /// 切换当前曲目的喜欢状态（复用既有本地库 `toggle_like` 与在线曲目分支）。
    pub(crate) fn toggle_current_like(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature="online_sources")]
        if let Some(item)=crate::ui::library::mixed_catalog::current_catalog(cx){
            crate::ui::library::mixed_catalog::toggle_like(item,cx);
            return;
        }
        let track_id = self.current_library_track.as_ref().map(|t| t.id);
        if let Some(track_id) = track_id {
            toggle_like(track_id, cx.entity(), cx);
        } else {
            #[cfg(feature = "kugou")]
            {
                if let Some(online) = self.online_track.clone() {
                    match &online {
                        OnlinePlayingTrack::Kugou(track) => {
                            if self.is_online_liked {
                                kugou_unlike_track(cx, track);
                            } else {
                                kugou_like_track(cx, track);
                            }
                        }
                    }
                    self.is_online_liked = !self.is_online_liked;
                    cx.notify();
                }
            }
        }
    }

    /// 本区右端的星标按钮：曲目被喜欢时（音乐库行或在线音源）填充，切换适用于当前
    /// 曲目的那套喜欢状态。
    fn like_button(&self, cx: &Context<Self>, is_liked_filled: bool, track_id: Option<i64>) -> Div {
        let theme = cx.global::<Theme>();
        let dark = theme.text.red > 0.5;

        div().pb(px(6.0)).h_full().flex().ml_auto().child(
            div()
                .id("info-like")
                .my_auto()
                .rounded_full()
                .border_1()
                .border_color(rgba(0x00_00_00_00))
                .p(px(4.0))
                .cursor_pointer()
                .hover(move |s| meliora_ui_core::glass::droplet_hover(s, dark))
                .active(move |s| meliora_ui_core::glass::droplet_active(s, dark))
                .child(
                    icon(if is_liked_filled { STAR_FILLED } else { STAR })
                        .size(ICON_SM)
                        .text_color(if is_liked_filled {
                            theme.liked_song
                        } else {
                            theme.text_secondary
                        }),
                )
                .tooltip(build_tooltip(like_action_label(is_liked_filled)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(track_id) = track_id {
                        toggle_like(track_id, cx.entity(), cx);
                    } else {
                        this.toggle_current_like(cx);
                    }
                })),
        )
    }

    /// 清掉所有由曲目派生的状态并启动一次全新的音乐库解析。名称/艺术家/专辑来自元数据模型
    /// 或队列条目；DB 派生的状态在后台解析完成时落地。
    fn update_current_track_state(
        &mut self,
        current_track: Option<&CurrentTrack>,
        cx: &mut Context<Self>,
    ) {
        self.current_track_path = current_track.map(|track| track.get_path().clone());
        self.track_name = None;
        self.artist_name = None;
        self.album_name = None;
        self.current_library_track = None;
        self.can_navigate_to_album = false;
        self.can_navigate_to_artist = false;
        self.is_liked = None;
        self.current_artwork
            .set_track(self.current_track_path.as_deref());
        self.image_element_key = self.image_element_key.wrapping_add(1);

        self.spawn_library_resolve(cx);
    }

    /// 在 runtime 上解析当前曲目的音乐库行、艺术家可否导航、专辑名与喜欢状态——每次解析
    /// 后台 DB 查询，不阻塞 UI 线程。代号守卫会丢弃来自已经切走的曲目的结果；
    /// 落地之前本区继续显示已知的元数据（名称/艺术家/专辑/封面），只是没有音乐库动作。
    fn spawn_library_resolve(&mut self, cx: &mut Context<Self>) {
        let Some(track_path) = self.current_track_path.clone() else {
            return;
        };
        self.library_resolve_generation += 1;
        let generation = self.library_resolve_generation;
        let pool = cx.global::<crate::ui::app::Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let resolved = meliora_core::RUNTIME
                .spawn(async move {
                    let track = meliora_library::db::get_track_by_path(&pool, &track_path)
                        .await
                        .ok()
                        .flatten();
                    let track = track?;
                    let can_navigate_to_artist =
                        meliora_library::db::artist_ids_for_track(&pool, track.id)
                            .await
                            .map(|v| !v.is_empty())
                            .unwrap_or(false);
                    let album_title = match track.album_id {
                        Some(album_id) => meliora_library::db::get_album_by_id(&pool, album_id)
                            .await
                            .ok()
                            .map(|album| album.title.0.clone())
                            .filter(|title| !title.trim().is_empty()),
                        None => None,
                    };
                    let is_liked = meliora_library::db::playlist_has_track(
                        &pool,
                        LIKED_SONGS_PLAYLIST_ID,
                        track.id,
                    )
                    .await
                    .ok()
                    .flatten();

                    Some((
                        (*track).clone(),
                        can_navigate_to_artist,
                        album_title,
                        is_liked,
                    ))
                })
                .await;

            this.update(cx, |this, cx| {
                if this.library_resolve_generation != generation {
                    return;
                }
                // 查询出错或非音乐库（在线）路径就让已清空的状态原地保留——与同步路径
                // 得到 None 的结果一样。
                if let Ok(Some((track, can_navigate_to_artist, album_title, is_liked))) = resolved {
                    this.current_library_track = Some(Rc::new(track));
                    this.can_navigate_to_album = this
                        .current_library_track
                        .as_ref()
                        .is_some_and(|t| t.album_id.is_some());
                    this.can_navigate_to_artist = can_navigate_to_artist;
                    if this.album_name.is_none() {
                        this.album_name = album_title;
                    }
                    this.is_liked = is_liked;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn current_image_key(&self, cx: &App) -> Option<ManagedImageKey> {
        // Queue position zero is also the stopped sentinel. Never display a
        // queued cover as the current song when playback has not opened one.
        if *self.playback_info.playback_state.read(cx)==PlaybackState::Stopped || self.current_track_path.is_none(){return None;}
        #[cfg(feature = "online_sources")]
        let online_cover_key = self.queue_item_data.as_ref().and_then(|data| {
            data.read(cx).as_ref().and_then(|data| {
                // A catalog item has a stable identity marker. SongChanged can
                // precede QueuePositionChanged; don't flash the prior cover.
                // Legacy remote providers retain their URL-refresh contract.
                if data.catalog_cover.is_some() && self.queue_artwork_path != self.current_track_path { return None; }
                ManagedImageKey::queue_cover(data, false)
            })
        });
        #[cfg(not(feature = "online_sources"))]
        let online_cover_key: Option<ManagedImageKey> = {
            let _ = cx;
            None
        };

        self.current_library_track
            .as_ref()
            .map(|track| ManagedImageKey::Track(track.id))
            .or(online_cover_key)
            .or_else(|| {
                self.current_track_path
                    .as_ref()
                    .map(|p| ManagedImageKey::track_file(p))
            })
    }

    fn wrap_with_context_menu(
        &self,
        menu_id: &'static str,
        target: impl IntoElement + 'static,
        cx: &App,
    ) -> AnyElement {
        // 没匹配到身份的在线曲目会让菜单只剩 0 项（艺术家/专辑/喜欢/加入全都以音乐库
        // 曲目为键，而"显示位置"对流是隐藏的）——干脆不要挂这个弹层。
        #[cfg(feature = "kugou")]
        let menu_has_items = self.current_library_track.is_some() || self.online_track.is_some();
        #[cfg(not(feature = "kugou"))]
        let menu_has_items = self.current_library_track.is_some();

        if menu_has_items
            && (self.current_track_path.is_some() || self.current_library_track.is_some())
        {
            // 在线曲目：把"在文件管理器中显示"换成下载动作
            #[cfg(feature = "kugou")]
            let online_download = self.online_track.clone().map(|track| match track {
                OnlinePlayingTrack::Kugou(track) => (
                    SharedString::from(crate::ui::kugou::download_label()),
                    Rc::new(move |cx: &mut App| {
                        crate::ui::kugou::download_track_ui(cx, track.clone())
                    }) as Rc<dyn Fn(&mut App)>,
                ),
            });
            #[cfg(not(feature = "kugou"))]
            #[allow(clippy::type_complexity)]
            let online_download: Option<(SharedString, Rc<dyn Fn(&mut App)>)> = None;

            context(menu_id)
                .when(menu_id == "info-section-context", |c| {
                    c.w_full().min_w(px(0.0)).overflow_x_hidden()
                })
                .with(target)
                .child(
                    div()
                        .child(InfoSectionContextMenu::new(
                            self.current_track_path.clone(),
                            self.current_library_track.clone(),
                            self.can_navigate_to_artist,
                            self.is_liked,
                            online_download,
                        )),
                )
                .into_any_element()
        } else {
            target.into_any_element()
        }
    }

    pub(super) fn artwork_snapshot(&self)->CurrentArtwork {self.current_artwork.clone()}

    /// One artwork element for the whole detail transition. Use the same
    /// render-cache size and image identity as the final detail artwork.
    pub(super) fn render_morph_cover(&self,width:f32,height:f32,radius:f32,right_fade:f32,live_frame:Option<Arc<gpui::RenderImage>>,angle:Option<f32>,cx:&App) -> AnyElement {
        if let Some(ready) = crate::ui::immersive::dynamic_cover::ready_for_current(cx)
            && self.current_track_path.as_deref() == Some(ready.track_path.as_ref())
        {
            let frame = live_frame.unwrap_or(ready.poster_frame);
            return div()
                .id("now-playing-shared-cover")
                .w(px(width))
                .h(px(height))
                .rounded(px(radius))
                .overflow_hidden()
                .child(if let Some(angle) = angle {
                    canvas(|_, _, _| (), move |bounds, _, window, _| {
                        let image_bounds = ObjectFit::Cover.get_bounds(bounds, frame.size(0));
                        let _ = window.paint_image_with_uv_rotation(bounds, image_bounds, Corners::all(px(radius)), frame.clone(), 0, false, angle);
                    }).size_full().into_any_element()
                } else if right_fade > 0.001 {
                    let corners = Corners {
                        top_left: px(radius),
                        top_right: px(radius),
                        bottom_right: px(radius),
                        bottom_left: px(radius),
                    };
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let image_bounds =
                                ObjectFit::Cover.get_bounds(bounds, frame.size(0));
                            let _ = window.paint_image_with_right_fade(
                                bounds,
                                image_bounds,
                                corners,
                                frame.clone(),
                                0,
                                right_fade,
                            );
                        },
                    )
                    .size_full()
                    .into_any_element()
                } else {
                    img(frame)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(px(radius))
                        .into_any_element()
                })
                .into_any_element();
        }
        let theme=cx.global::<Theme>();
        let key=self.current_image_key(cx);
        div().id("now-playing-shared-cover").w(px(width)).h(px(height)).rounded(px(radius))
            .when(key.is_none(),|d|d.bg(theme.album_art_background.opacity(1.-right_fade)))
            .overflow_hidden()
            .when_some(key, |d,key| d.child({
                let art = managed_image(("now-playing-morph-art",self.image_element_key),key.clone())
                    .fallback_frame(self.current_artwork.for_current_track(&key, self.current_track_path.as_deref()))
                    .capture_current(self.current_artwork.clone())
                    .thumb_max(512).size_full().object_fit(ObjectFit::Cover).rounded(px(radius)).right_fade(right_fade)
                    ;
                if let Some(angle) = angle { art.disc_texture(angle, false) } else { art }
            })).into_any_element()
    }

    pub(crate) fn render_cover_slot(
        &self,
        entity: WeakEntity<Self>,
        cover_size: f32,
        corner_radius: f32,
        floating_island: bool,
        disc:Option<(f32,bool)>,
        cx: &App,
    ) -> AnyElement {
        if floating_island {
            self.island_cover_radius.set(corner_radius);
            self.island_disc_angle.set(disc.map(|(angle, _)| angle));
        }
        let image_key = self.current_image_key(cx);
        let image_element_key = self.image_element_key;
        let theme = cx.global::<Theme>();
        let state = self.playback_info.playback_state.read(cx);
        let has_dynamic = floating_island
            && crate::ui::immersive::dynamic_cover::ready_for_current(cx).is_some();

        let has_image = image_key.is_some();
        let cover = div()
            .id("album-art")
            .relative()
            .rounded(px(corner_radius))
            .when(!has_image && !has_dynamic, |s| s.bg(theme.album_art_background))
            .shadow_sm()
            .when(*state == PlaybackState::Playing, |s| s.shadow_md())
            .w(px(cover_size))
            .h(px(cover_size))
            .flex_shrink_0()
            .overflow_hidden()
            .cursor_pointer()
            .on_hover(move |is_hovering: &bool, _, cx| {
                if floating_island { return; }
                let is_hovering = *is_hovering;
                let _ = entity.update(cx, |this, cx| {
                    if this.is_hovering_art != is_hovering {
                        this.is_hovering_art = is_hovering;
                        cx.notify();
                    }
                });
            })
            // ListenFree FloatingPlayer.qml:151–159, AppShell.qml:1353:
            // single click on the floating artwork activates Now Playing; no hover popup.
            // Preserve the upstream double-click/hover policy for the separate compact row.
            .on_click(move |event: &ClickEvent, _, cx| {
                if floating_island || event.click_count() == 2 {
                    crate::ui::immersive::open_now_playing(cx);
                }
            })
            .when_some(image_key, |this: Stateful<Div>, key| {
                this.when(!floating_island && self.is_hovering_art, |this| {
                    this.child(
                        // 浮岛贴左边缘，改用 BottomLeft + snap_to_window 防止 256px 预览被左边缘裁切。
                        anchored()
                            .anchor(Anchor::BottomLeft)
                            .snap_to_window_with_margin(px(8.0))
                            .child(deferred(
                                div().id("album-art-preview").occlude().pb(px(16.0)).child(
                                    managed_image(
                                        ("album-art-preview-img", image_element_key),
                                        key.clone(),
                                    )
                                    .thumb_max(256)
                                    .uncached()
                                    .w(px(256.0))
                                    .h(px(256.0))
                                    .rounded(px(theme.radius_lg))
                                    .shadow_md(),
                                ),
                            )),
                    )
                })
                .child(
                    {
                        let fallback = self
                            .current_artwork
                            .for_current_track(&key, self.current_track_path.as_deref());
                        let art = managed_image(("album-art-thumb", image_element_key), key)
                            .fallback_frame(fallback)
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .rounded(px(corner_radius));
                        if floating_island {
                            // FloatingPlayer.qml sourcePixelSize: 256, independent of the
                            // 46/52 logical px geometry (also sharp at high DPI).
                            // Use RenderCache (not uncached) so reverse-close from Now Playing
                            // hits synchronously on Frame 0 with zero blank cover flash.
                            let art = art
                                .thumb_max(256)
                                .capture_current(self.current_artwork.clone());
                            if let Some((angle, animate)) = disc {
                                art.disc_texture(angle, animate)
                            } else {
                                art
                            }
                        } else {
                            art.uncached().thumb()
                        }
                    },
                )
            })
            .when(floating_island && has_dynamic, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(corner_radius))
                        .overflow_hidden()
                        .child(self.island_dynamic_cover.clone()),
                )
            });

        self.wrap_with_context_menu("info-section-cover-context", cover, cx)
    }

    pub(crate) fn render_track_info_slot(
        &self,
        show_sample_rate_badge: bool,
        cx: &App,
    ) -> AnyElement {
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let state = *self.playback_info.playback_state.read(cx);
        let sample_rate = *self.playback_info.sample_rate.read(cx);
        let album_navigation_track = self
            .can_navigate_to_album
            .then(|| self.current_library_track.clone())
            .flatten();
        let artist_navigation_track = self
            .can_navigate_to_artist
            .then(|| self.current_library_track.clone())
            .flatten();
        let album_for_subtitle = album_navigation_track.clone();

        let text_block = if state == PlaybackState::Stopped {
            div()
                .id("info-section")
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.0))
                .w_full()
                .min_w(px(0.0))
                .overflow_x_hidden()
                .child(
                    div()
                        .id("info-section-track-name")
                        .line_height(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.0))
                        .text_color(theme.text)
                        .text_ellipsis()
                        .w_full()
                        .min_w(px(0.0))
                        .child(tr!(
                            "APP_NAME",
                            "ListenFree Next",
                            #description="Use the english name everywhere unless this \
                                is strictly disagreeable."
                        )),
                )
                .child(
                    div()
                        .id("info-section-subtitle")
                        .line_height(px(14.0))
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .text_ellipsis()
                        .w_full()
                        .min_w(px(0.0))
                        .child(tr!("NO_TRACK", "Nothing playing")),
                )
        } else {
            let title_text = self
                .track_name
                .clone()
                .unwrap_or_else(|| tr!("UNKNOWN_TRACK", "Unknown Track").into());
            let artist_text = self
                .artist_name
                .clone()
                .unwrap_or_else(|| tr!("UNKNOWN_ARTIST", "Unknown Artist").into());
            let album_text = self
                .album_name
                .clone()
                .filter(|album| !album.trim().is_empty());
            let subtitle_tooltip = match &album_text {
                Some(album) => SharedString::from(format!("{artist_text} / {album}")),
                None => artist_text.clone(),
            };
            let title_tooltip = match (sample_rate > 0 && !show_sample_rate_badge) {
                true => SharedString::from(format!(
                    "{title_text} ({})",
                    sample_rate_badge_text(sample_rate)
                )),
                false => title_text.clone(),
            };

            div()
                .id("info-section")
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.0))
                .w_full()
                .min_w(px(0.0))
                .overflow_x_hidden()
                .child(
                    div()
                        .id("info-section-track-name")
                        .line_height(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.0))
                        .text_color(theme.text)
                        .text_ellipsis()
                        .w_full()
                        .min_w(px(0.0))
                        .tooltip(build_tooltip(title_tooltip))
                        .when_some(album_navigation_track, |this, track| {
                            this.cursor_pointer().on_click(move |_, _, cx| {
                                navigate_to_track_album_and_reveal(cx, &track);
                            })
                        })
                        .child(title_text),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .w_full()
                        .min_w(px(0.0))
                        .overflow_x_hidden()
                        .child(
                            div()
                                .id("info-section-subtitle")
                                .flex()
                                .items_center()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_x_hidden()
                                .line_height(px(14.0))
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .tooltip(build_tooltip(subtitle_tooltip))
                                .child(
                                    div()
                                        .id("info-section-artist-name")
                                        .text_ellipsis()
                                        .min_w(px(0.0))
                                        .flex_shrink(1.0)
                                        .when_some(artist_navigation_track, |this, track| {
                                            this.cursor_pointer().on_click(move |ev, _, cx| {
                                                navigate_to_track_artist(cx, &track, ev.position());
                                            })
                                        })
                                        .child(artist_text),
                                )
                                .when_some(album_text, |row, album| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(3.0))
                                            .text_color(theme.text_disabled)
                                            .child("/"),
                                    )
                                    .child(
                                        div()
                                            .id("info-section-album-name")
                                            .text_ellipsis()
                                            .min_w(px(0.0))
                                            .flex_shrink(1.0)
                                            .when_some(album_for_subtitle, |this, track| {
                                                this.cursor_pointer().on_click(move |_, _, cx| {
                                                    navigate_to_track_album_and_reveal(cx, &track);
                                                })
                                            })
                                            .child(album),
                                    )
                                }),
                        )
                        .when(show_sample_rate_badge && sample_rate > 0, |container| {
                            let is_hires = sample_rate >= 88_200;
                            let badge_text = sample_rate_badge_text(sample_rate);
                            let (badge_bg, badge_border, badge_text_col) = if is_hires {
                                (
                                    Rgba::new(0.95, 0.75, 0.30, 0.14),
                                    Rgba::new(0.95, 0.75, 0.30, 0.32),
                                    Rgba::new(0.98, 0.82, 0.38, 1.0),
                                )
                            } else {
                                (
                                    theme.elevated_background,
                                    theme.elevated_border_color,
                                    theme.text_secondary,
                                )
                            };
                            container.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(4.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(badge_bg)
                                    .border_1()
                                    .border_color(badge_border)
                                    .text_size(px(9.5))
                                    .line_height(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(badge_text_col)
                                    .child(badge_text),
                            )
                        }),
                )
        };

        self.wrap_with_context_menu("info-section-context", text_block, cx)
    }
}

impl Render for InfoSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::InfoSection);
        let theme = cx.global::<Theme>();
        let state = *self.playback_info.playback_state.read(cx);
        let (has_track, is_liked_filled) = self.favorite_state(cx);
        let track_id = self.current_library_track.as_ref().map(|t| t.id);

        div()
            .flex()
            .items_center()
            .w_full()
            .h_full()
            .px(px(12.0))
            .gap(px(10.0))
            .overflow_x_hidden()
            .child(self.render_cover_slot(cx.entity().downgrade(), 36.0, theme.radius_sm, false, None, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(self.render_track_info_slot(true, cx)),
            )
            .when(state != PlaybackState::Stopped && has_track, |row| {
                row.child(self.like_button(cx, is_liked_filled, track_id))
            })
    }
}
