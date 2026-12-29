mod metadata_artwork;
pub(crate) mod collection_morph;
#[cfg(feature = "online_sources")]
mod metadata_match_host;
#[cfg(feature = "online_sources")]
pub(crate) mod lyric_match_host;
#[cfg(feature = "online_sources")]
pub(crate) fn dismiss_lyric_match_on_source_change(cx:&mut gpui::App) {
    cx.defer(|cx| {
        if let Some(window)=crate::ui::app::find_main_window(cx) {
            let _=window.update(cx,|main,window,cx|{
                main.lyric_direct_generation=main.lyric_direct_generation.wrapping_add(1);
                if main.lyric_match.take().is_some() {
                    if let Some(editor)=main.track_editor.as_ref().filter(|e|e.read(cx).session().is_open()) {
                        editor.read(cx).lyric_return_focus(cx).focus(window,cx);
                    } else {
                        main.immersive_view.update(cx,|v,cx|v.restore_focus_after_editor(cx));
                    }
                    cx.notify();
                }
            });
        }
    });
}

#[allow(dead_code, unused_imports)]
pub(crate) mod metadata_match;
use rustc_hash::FxHashMap;
use std::{path::PathBuf, time::{Duration,Instant}};

use album_view::AlbumView;
use artist_detail_view::ArtistDetailView;
use artist_view::ArtistView;
use cntp_i18n::tr;
use files_view::FilesView;
use gpui::{prelude::FluentBuilder, *};
use release_view::ReleaseView;
use tracing::debug;
use track_view::TrackView;

use super::models::Models;
use crate::ui::storage::DEFAULT_SPLIT_FRACTION;
use crate::ui::{
    command_palette::{CommandCategory, CommandManager, CommandSpec},
    components::{
        resizable::{ResizeEdge, resizable},
        table::table_data::capped_table_width,
    },
    library::{
        playlist_view::{Import, PlaylistView},
        update_playlist::UpdatePlaylist,
    },
    library_access::LibraryAccess,
    util::two_column_enabled,
};
use meliora_library::scan::ScanEvent;

#[derive(Clone, Default)]
struct ScrollStateStorage {
    /// 滚动记忆按导航消息键存（上游 e15e8ba 的 FxHashMap 方案）：详情页是
    /// 「页面实例」粒度，四个固定字段装不下，哈希键天然覆盖任意多的专辑/
    /// 歌手/歌单。存取两侧都是原始 offset 值的原样往返（不做符号归一）。
    scroll_offsets: FxHashMap<ViewSwitchMessage, f32>,
    flow_album_index: Option<usize>,
    online_offsets: std::collections::HashMap<String,f32>,
    files_expanded: Vec<PathBuf>,
    my_lists_state: Option<my_lists::MyListsNavigationState>,
}

/// 滚动记忆的键：详情页把「跳转到曲目」的 target 分量抹掉，让同一详情页的
/// 不同入口（点封面进、点曲目跳进）共享一份滚动位置。
fn persisted_scroll_key(message: ViewSwitchMessage) -> Option<String> {
    Some(match message {
        ViewSwitchMessage::Albums => "albums".into(),
        ViewSwitchMessage::Tracks => "songs".into(),
        ViewSwitchMessage::Artists => "artists".into(),
        ViewSwitchMessage::Files => "files".into(),
        ViewSwitchMessage::MyLists => "my-lists".into(),
        ViewSwitchMessage::Playlist(id) => format!("playlist/{id}"),
        ViewSwitchMessage::Release(id, _) => format!("album/{id}"),
        ViewSwitchMessage::Artist(id) => format!("artist/{id}"),
        _ => return None,
    })
}

fn parse_persisted_scroll_key(key: &str) -> Option<ViewSwitchMessage> {
    Some(match key {
        "albums" => ViewSwitchMessage::Albums,
        "songs" => ViewSwitchMessage::Tracks,
        "artists" => ViewSwitchMessage::Artists,
        "files" => ViewSwitchMessage::Files,
        "my-lists" => ViewSwitchMessage::MyLists,
        _ => {
            let (kind, id) = key.split_once('/')?;
            let id: i64 = id.parse().ok()?;
            match kind {
                "playlist" => ViewSwitchMessage::Playlist(id),
                "album" => ViewSwitchMessage::Release(id, None),
                "artist" => ViewSwitchMessage::Artist(id),
                _ => return None,
            }
        }
    })
}

pub(crate) fn valid_online_scroll_key(key:&str)->bool {
    matches!(key,"online-discover"|"online-playlists"|"online-search/songs"|"online-search/albums"|"online-search/playlists")
    || key.strip_prefix("online-detail/").is_some_and(|hash|
        hash.len()==64 && hash.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}
pub(crate) fn valid_persisted_scroll_key(key:&str)->bool{
    key=="album-flow" || parse_persisted_scroll_key(key).is_some() || valid_online_scroll_key(key)
}

impl ScrollStateStorage {
    fn from_saved(saved: &std::collections::HashMap<String, f32>) -> Self {
        let scroll_offsets = saved
            .iter()
            .filter_map(|(key, v)| {
                let route = parse_persisted_scroll_key(key)?;
                v.is_finite().then_some((route, *v))
            })
            .collect::<FxHashMap<_, _>>();
        let my_lists_state = scroll_offsets.get(&ViewSwitchMessage::MyLists).map(|v| {
            my_lists::MyListsNavigationState {
                tab: my_lists::CollectionTab::Playlists,
                scroll_y: v.max(0.0),
            }
        });
        Self {
            scroll_offsets,
            flow_album_index:saved.get("album-flow").filter(|v|v.is_finite()&&**v>=0.).map(|v|*v as usize),
            online_offsets:saved.iter().filter(|(k,v)|valid_online_scroll_key(k)&&v.is_finite())
                .map(|(k,v)|(k.clone(),*v)).collect(),
            my_lists_state,
            files_expanded: Vec::new(),
        }
    }

    fn persisted(&self) -> std::collections::HashMap<String, f32> {
        let mut offsets:std::collections::HashMap<String,f32>=self.scroll_offsets
            .iter()
            .filter_map(|(k, v)| {
                if !v.is_finite() {
                    return None;
                }
                Some((persisted_scroll_key(*k)?, *v))
            })
            .collect();
        if let Some(index)=self.flow_album_index{offsets.insert("album-flow".into(),index as f32);}
        offsets.extend(self.online_offsets.iter().map(|(k,v)|(k.clone(),*v)));
        offsets
    }
}

/// Only one live library; capture its actual scroll handles with app_data
/// on normal exit and the existing periodic save, even without navigation.
#[derive(Clone)]
pub(crate) struct LibraryScrollHost(pub WeakEntity<Library>);
impl Global for LibraryScrollHost {}

pub(crate) fn capture_library_scroll(cx: &App) -> std::collections::HashMap<String, f32> {
    if !cx
        .global::<meliora_settings::SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .remember_scroll_position
    {
        return std::collections::HashMap::new();
    }
    if let Some(view) = cx
        .try_global::<LibraryScrollHost>()
        .and_then(|host| host.0.upgrade())
    {
        let view = view.read(cx);
        let mut state = view.scroll_state.clone();
        Library::save_scroll_state(&view.view, &mut state, cx);
        Library::save_left_flow(&view.view,view.left_view.as_ref(),&mut state,cx);
        Library::save_collection_flow(view.flow_collection.as_ref(),&mut state,cx);
        state.persisted()
    } else {
        cx.global::<Models>().library_scroll_offsets.clone()
    }
}

fn scroll_storage_key(message: &ViewSwitchMessage) -> ViewSwitchMessage {
    match message {
        ViewSwitchMessage::Release(id, _) => ViewSwitchMessage::Release(*id, None),
        other => *other,
    }
}

pub mod add_to_playlist;
pub(crate) mod album_view;
pub(crate) mod artist_detail_view;
pub(crate) mod artist_view;
pub mod collection_summary;
pub mod context_menus;
pub mod files_view;
#[cfg(feature = "kugou")]
mod kugou_playlists;
#[cfg(feature = "kugou")]
mod kugou_ranks;

/// 账号身份变了（登录/登出或换了一个账号）：丢掉所有以登录用户为键的会话缓存。
#[cfg(feature = "kugou")]
pub(crate) fn invalidate_online_account_caches(cx: &mut App) {
    kugou_playlists::invalidate_cached_playlists();
    kugou_ranks::invalidate_cached_recommend();
    // 喜欢缓存（星标 + unlike 用的 fileid）同属账号键：登录成功（on_login）与登出
    // 都经本函数，换号后旧账号的喜欢状态不再点亮星标、不再误删旧账号列表。
    meliora_core::online_sources::kugou::invalidate_liked_cache();
    // 直链缓存同理：条目是旧账号会话签发的签名 URL，换号后若命中会 403/无声。
    // 清空后新账号的首次播放会重新取自己的 URL（30min TTL 内也不会复用旧凭据）。
    meliora_core::online_sources::kugou::invalidate_stream_url_cache();
    // 代际信号递增：挂载中的在线歌单/榜单/发现页视图 observe 它按新登录态
    // 重建展示数据——设置是独立窗口，主窗的 kugou 页在换号期间仍挂载，
    // 只清缓存不发事件会让它滞留旧账号的歌单、榜单与星标。
    let next = if cx.has_global::<KugouAccountEpoch>() {
        cx.global::<KugouAccountEpoch>().0 + 1
    } else {
        1
    };
    cx.set_global(KugouAccountEpoch(next));
}

/// 在线账号代际：登录/登出/换号递增。kugou 视图 observe 它触发重载。
#[cfg(feature = "kugou")]
#[derive(Clone, Copy, Default)]
pub(crate) struct KugouAccountEpoch(pub(crate) u64);

#[cfg(feature = "kugou")]
impl gpui::Global for KugouAccountEpoch {}
#[cfg(feature = "kugou")]
mod kugou_view_common;
pub mod missing_folder_dialog;
pub(crate) mod my_lists;
#[cfg(feature = "online_sources")]
pub(crate) mod saved_catalog;
#[cfg(feature = "online_sources")]
pub(crate) mod mixed_catalog;
#[cfg(feature = "online_sources")]
pub(crate) mod listenfree_radio;
#[cfg(feature = "online_sources")]
pub(crate) mod radio_host;
#[cfg(feature = "online_sources")]
pub(crate) mod listenfree_online_playlists;
#[cfg(feature = "online_sources")]
pub(crate) mod online_playlist_host;
pub(crate) mod local_favorites;
pub mod playlist_view;
mod release_view;
pub mod sidebar;
mod table_shell;
mod table_view_header;
pub(crate) mod track_editor;
pub(crate) mod track_editor_io;
pub(crate) mod pending_local_lyrics;
pub(crate) mod track_editor_host;
pub(crate) mod remove_local;
pub mod track_item;
mod track_view;
mod update_playlist;
pub mod view_header;

actions!(library, [NavigateBack, NavigateForward, EscapeBack]);

pub use meliora_ui_core::navigation::{NavigationHistory, ViewSwitchMessage};

/// 钉在详情视图宿主（专辑/发行版）上的绝对定位关闭按钮。
pub fn detail_close_button(id: impl Into<ElementId>) -> impl IntoElement {
    crate::ui::components::nav_button::nav_button(id, crate::ui::components::icons::CROSS)
        .absolute()
        .top(px(12.0))
        .right(px(18.0))
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(EscapeBack), cx);
        })
        .tooltip(crate::ui::components::tooltip::build_tooltip(tr!(
            "CLOSE_RELEASE_DETAIL",
            "Close"
        )))
}

/// 跟踪用户当前所处的顶层分区，好让依赖上下文的动作（比如「向上」）行为正确。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibrarySection {
    Albums,
    Artists,
    Tracks,
    Files,
    Playlists,
}

impl LibrarySection {
    /// 从导航消息推出所属分区。对有歧义的消息（例如 `Release`）返回 `None`，
    /// 让它们保持当前分区。
    fn from_message(msg: &ViewSwitchMessage) -> Option<Self> {
        match msg {
            ViewSwitchMessage::Albums => Some(Self::Albums),
            ViewSwitchMessage::Tracks => Some(Self::Tracks),
            ViewSwitchMessage::Artists | ViewSwitchMessage::Artist(_) => Some(Self::Artists),
            ViewSwitchMessage::Files => Some(Self::Files),
            ViewSwitchMessage::Playlist(_) | ViewSwitchMessage::MyLists => Some(Self::Playlists),
            // Release 可能出现在 Albums 或 Artists 下——保持当前分区。
            ViewSwitchMessage::Release(_, _) => None,
            #[cfg(feature = "online_sources")]
            ViewSwitchMessage::OnlineDiscover | ViewSwitchMessage::OnlineSearch | ViewSwitchMessage::OnlineCollection(..) | ViewSwitchMessage::Radio | ViewSwitchMessage::OnlinePlaylists => None,
            // 酷狗页面不属于本地库分区——保持当前分区。
            #[cfg(feature = "kugou")]
            ViewSwitchMessage::KugouPlaylists | ViewSwitchMessage::KugouRanks => None,
            ViewSwitchMessage::Back | ViewSwitchMessage::Forward | ViewSwitchMessage::Refresh => {
                None
            }
        }
    }
}

#[derive(Clone)]
enum LibraryView {
    Album(Entity<AlbumView>),
    Tracks(Entity<TrackView>),
    Release(Entity<ReleaseView>),
    Playlist(Entity<PlaylistView>),
    MyLists(Entity<my_lists::MyListsView>),
    #[cfg(feature = "online_sources")]
    OnlineCatalog(Entity<crate::ui::search::online_catalog::OnlineCatalog>),
    #[cfg(feature = "online_sources")]
    Radio(Entity<radio_host::RadioHost>),
    #[cfg(feature = "online_sources")]
    OnlinePlaylists(Entity<online_playlist_host::OnlinePlaylistHost>),
    Artists(Entity<ArtistView>),
    ArtistDetail(Entity<ArtistDetailView>),
    Files(Entity<FilesView>),
    #[cfg(feature = "kugou")]
    KugouPlaylists(Entity<kugou_playlists::KugouPlaylistsView>),
    #[cfg(feature = "kugou")]
    KugouRanks(Entity<kugou_ranks::KugouRanksView>),
}

impl LibraryView {
    fn split_key(&self) -> &'static str {
        match self {
            LibraryView::Album(_) => "albums",
            LibraryView::Tracks(_) => "tracks",
            LibraryView::Artists(_) => "artists",
            LibraryView::Playlist(_) | LibraryView::MyLists(_) => "playlist",
            LibraryView::Release(_) => "albums",
            LibraryView::ArtistDetail(_) => "artists",
            LibraryView::Files(_) => "files",
            #[cfg(feature = "online_sources")]
            LibraryView::OnlineCatalog(_) | LibraryView::Radio(_) | LibraryView::OnlinePlaylists(_) => "albums",
            #[cfg(feature = "kugou")]
            LibraryView::KugouPlaylists(_) => "albums",
            #[cfg(feature = "kugou")]
            LibraryView::KugouRanks(_) => "albums",
        }
    }
}

/// Holds the real album flow while its collection detail is open. The source
/// is not re-queried on Back; its finite selected index, filter and GPU cover
/// cache remain the same entity, just as QML's navigationCache.
struct FlowCollection {
    source_view:Entity<AlbumView>,
    source:collection_morph::Source,
    artwork:crate::ui::components::managed_image::CurrentArtwork,
    motion:collection_morph::Motion,
    last_target:Option<collection_morph::Geometry>,
    close_message:Option<ViewSwitchMessage>,
}
impl FlowCollection {
    fn present_source(&self,blocked:bool,hide:bool,cx:&mut App){
        let album=self.source_view.read(cx).clone();
        album.set_collection_presentation(blocked,hide.then_some(self.source.album_id),cx);
    }
}

pub struct Library {
    view: LibraryView,
    flow_collection:Option<FlowCollection>,
    suppress_fade_for_current:bool,
    library_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    left_view: Option<LibraryView>,
    right_view: Option<LibraryView>,
    section: LibrarySection,
    update_playlist: Entity<UpdatePlaylist>,
    focus_handle: FocusHandle,
    scroll_state: ScrollStateStorage,
    reclaim_focus: bool,
    remember_scroll: bool,
    album_layout: meliora_settings::interface::AlbumLayout,
    _focus_lost_sub: Option<Subscription>,
}

/// 视图切换消息是否与当前库视图同页——导航历史"同页不记"判据的另一半。
/// B4d 起 NavigationHistory 迁 ui-core，但 `LibraryView` 是 bin 类型（孤儿规则），
/// 此判据留在 bin 作为自由函数（原 ViewSwitchMessage 固有方法）。
fn navigation_view_matches(msg: &ViewSwitchMessage, lv: &LibraryView) -> bool {
    if matches!(
        (lv, msg),
        (LibraryView::Album(_), ViewSwitchMessage::Albums)
            | (LibraryView::Tracks(_), ViewSwitchMessage::Tracks)
            // ArtistDetail：不缓存——不加额外存储就无法验证 id 是否仍然匹配
            | (LibraryView::Artists(_), ViewSwitchMessage::Artists)
            | (LibraryView::Files(_), ViewSwitchMessage::Files)
            | (LibraryView::MyLists(_), ViewSwitchMessage::MyLists)
    ) {
        return true;
    }

    #[cfg(feature = "kugou")]
    if matches!(
        (lv, msg),
        (
            LibraryView::KugouPlaylists(_),
            ViewSwitchMessage::KugouPlaylists
        ) | (LibraryView::KugouRanks(_), ViewSwitchMessage::KugouRanks)
    ) {
        return true;
    }

    false
}

fn make_view(
    message: &ViewSwitchMessage,
    cx: &mut App,
    model: &Entity<NavigationHistory>,
    scroll_state: &ScrollStateStorage,
) -> LibraryView {
    // 每个页面实例（新导航、前进/后退/刷新、启动）都会在用户导航频率上经过这里；
    // 在此采样内存，可以把周期探针解释不了的那部分浏览驱动阶跃归因出来。
    crate::log_mem_event(&format!("library view: {message:?}"));

    match message {
        ViewSwitchMessage::Albums => LibraryView::Album(AlbumView::new(
            cx,
            model.clone(),
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
            scroll_state.flow_album_index,
        )),
        ViewSwitchMessage::Tracks => LibraryView::Tracks(TrackView::new(
            cx,
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        ViewSwitchMessage::Artists => LibraryView::Artists(ArtistView::new(
            cx,
            model.clone(),
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        ViewSwitchMessage::Files => LibraryView::Files(FilesView::new(
            cx,
            scroll_state.files_expanded.clone(),
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        ViewSwitchMessage::Release(id, target_track_id) => LibraryView::Release(ReleaseView::new(
            cx,
            *id,
            *target_track_id,
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        ViewSwitchMessage::Artist(id) => LibraryView::ArtistDetail(ArtistDetailView::new(
            cx,
            *id,
            model.clone(),
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        ViewSwitchMessage::MyLists => {
            let view = my_lists::MyListsView::new(cx, model.clone());
            let filter = model
                .read(cx)
                .route_filter(ViewSwitchMessage::MyLists)
                .to_owned();
            view.update(cx, |view, cx| {
                view.set_filter_text(filter, cx);
                if let Some(state) = scroll_state.my_lists_state {
                    view.restore_navigation_state(state, cx);
                }
            });
            LibraryView::MyLists(view)
        }
        ViewSwitchMessage::Playlist(id) => LibraryView::Playlist(PlaylistView::new(
            cx,
            *id,
            scroll_state
                .scroll_offsets
                .get(&scroll_storage_key(message))
                .copied(),
        )),
        #[cfg(feature = "kugou")]
        ViewSwitchMessage::KugouPlaylists => {
            LibraryView::KugouPlaylists(kugou_playlists::KugouPlaylistsView::new(cx))
        }
        #[cfg(feature = "kugou")]
        ViewSwitchMessage::KugouRanks => {
            LibraryView::KugouRanks(kugou_ranks::KugouRanksView::new(cx))
        }
        #[cfg(feature = "online_sources")]
        ViewSwitchMessage::OnlineDiscover | ViewSwitchMessage::OnlineSearch | ViewSwitchMessage::OnlineCollection(..) => LibraryView::OnlineCatalog(crate::ui::search::online_catalog::host(cx)),
        #[cfg(feature = "online_sources")]
        ViewSwitchMessage::Radio => LibraryView::Radio(radio_host::host(cx)),
        #[cfg(feature = "online_sources")]
        ViewSwitchMessage::OnlinePlaylists => LibraryView::OnlinePlaylists(online_playlist_host::host(cx)),
        ViewSwitchMessage::Back => panic!("improper use of make_view (cannot make Back)"),
        ViewSwitchMessage::Forward => panic!("improper use of make_view (cannot make Forward)"),
        ViewSwitchMessage::Refresh => panic!("improper use of make_view (cannot make Refresh)"),
    }
}

/// 在共享历史实体上走一步历史（`go_back`/`go_forward`）并返回目的地
/// （光标能移动的话）。
fn step_history(
    history: &Entity<NavigationHistory>,
    cx: &mut App,
    step: fn(&mut NavigationHistory) -> Option<ViewSwitchMessage>,
) -> Option<ViewSwitchMessage> {
    history.update(cx, |history, cx| {
        let destination = step(history);
        cx.notify();
        destination
    })
}

fn library_section_from_history(history: &NavigationHistory) -> LibrarySection {
    LibrarySection::from_message(&history.current())
        .or_else(|| {
            history
                .last_matching(ViewSwitchMessage::is_key_page)
                .and_then(|message| LibrarySection::from_message(&message))
        })
        .unwrap_or(LibrarySection::Albums)
}

impl Library {
    /// 把即将离开的视图的滚动位置（外加文件视图的展开集合）快照进 `scroll_state`，
    /// 这样重建出来的视图能恢复读者读到的位置。
    fn save_scroll_state(view: &LibraryView, scroll_state: &mut ScrollStateStorage, cx: &App) {
        let (key, offset): (ViewSwitchMessage, Option<f32>) = match view {
            LibraryView::Album(v) => {
                if let Some(index)=v.read(cx).flow_index(cx){
                    scroll_state.flow_album_index=Some(index);
                    (ViewSwitchMessage::Albums,None)
                } else {(ViewSwitchMessage::Albums,Some(v.read(cx).get_scroll_offset(cx)))}
            },
            LibraryView::Tracks(v) => (
                ViewSwitchMessage::Tracks,
                Some(v.read(cx).get_scroll_offset(cx)),
            ),
            LibraryView::Artists(v) => (
                ViewSwitchMessage::Artists,
                Some(v.read(cx).get_scroll_offset(cx)),
            ),
            LibraryView::Files(v) => {
                scroll_state.files_expanded = v.read(cx).expanded_paths();
                (
                    ViewSwitchMessage::Files,
                    Some(v.read(cx).get_scroll_offset()),
                )
            }
            // 详情页从视图自身取 id 组键——离开时拿到的就是它
            LibraryView::Release(v) => (
                v.read(cx).scroll_storage_key(),
                Some(v.read(cx).get_scroll_offset()),
            ),
            LibraryView::ArtistDetail(v) => (
                v.read(cx).scroll_storage_key(),
                Some(v.read(cx).get_scroll_offset()),
            ),
            LibraryView::MyLists(v) => {
                scroll_state.my_lists_state = Some(v.read(cx).save_navigation_state());
                (
                    ViewSwitchMessage::MyLists,
                    Some(v.read(cx).get_scroll_offset(cx)),
                )
            }
            LibraryView::Playlist(v) => (
                v.read(cx).scroll_storage_key(),
                Some(v.read(cx).get_scroll_offset()),
            ),
            #[cfg(feature = "online_sources")]
            LibraryView::OnlineCatalog(v) => {
                if let Some((key,y))=v.read(cx).persisted_scroll(cx) {scroll_state.online_offsets.insert(key,y);}
                (ViewSwitchMessage::OnlineSearch,None)
            },
            #[cfg(feature = "online_sources")]
            LibraryView::Radio(_) => (ViewSwitchMessage::Radio, None),
            #[cfg(feature = "online_sources")]
            LibraryView::OnlinePlaylists(v) => {
                if let Some(y)=v.read(cx).persisted_scroll(cx) {scroll_state.online_offsets.insert("online-playlists".into(),y);}
                (ViewSwitchMessage::OnlinePlaylists,None)
            },
            // 在线页的滚动记忆暂不持久化（页面每次切标签重建）
            #[cfg(feature = "kugou")]
            LibraryView::KugouPlaylists(_) => (ViewSwitchMessage::KugouPlaylists, None),
            #[cfg(feature = "kugou")]
            LibraryView::KugouRanks(_) => (ViewSwitchMessage::KugouRanks, None),
        };
        if let Some(offset) = offset {
            scroll_state.scroll_offsets.insert(key, offset);
        }
    }

    // A two-column detail page may leave Cover Flow interactive on the left.
    // Capture its actual index too, without overwriting a regular grid offset.
    fn save_left_flow(view:&LibraryView,left:Option<&LibraryView>,state:&mut ScrollStateStorage,cx:&App){
        if !matches!(view,LibraryView::Album(_)) {
            if let Some(LibraryView::Album(album))=left {
                if let Some(index)=album.read(cx).flow_index(cx){state.flow_album_index=Some(index);}
            }
        }
    }

    fn save_collection_flow(collection:Option<&FlowCollection>,state:&mut ScrollStateStorage,cx:&App){
        if let Some(collection)=collection {
            if let Some(index)=collection.source_view.read(cx).flow_index(cx){state.flow_album_index=Some(index);}
        }
    }

    fn sync_visible_views(&mut self, model: &Entity<NavigationHistory>, cx: &mut App) {
        let history = model.read(cx);
        let current_msg = history.current();
        let two_column = two_column_enabled(cx);

        self.section = library_section_from_history(history);

        if two_column {
            if current_msg.is_detail_page() {
                self.right_view = Some(self.view.clone());

                let left_msg = history.last_matching(ViewSwitchMessage::is_key_page);

                let needs_new_left = match (&self.left_view, &left_msg) {
                    (None, Some(_)) | (Some(_), None) => true,
                    (Some(lv), Some(msg)) => !navigation_view_matches(msg, lv),
                    (None, None) => false,
                };

                if needs_new_left {
                    self.left_view = left_msg
                        .as_ref()
                        .map(|message| make_view(message, cx, model, &self.scroll_state));
                }
            } else {
                self.left_view = Some(self.view.clone());
                self.right_view = None;
            }
        } else {
            self.left_view = None;
            self.right_view = None;
        }
    }

    fn cancel_flow_collection(&mut self,cx:&mut Context<Self>){
        if let Some(collection)=self.flow_collection.take(){
            collection.present_source(false,false,cx);
            if let LibraryView::Release(release)=&self.view {
                release.update(cx,|release,cx|release.set_collection_morph(false,cx));
            }
        }
    }

    /// The original close action commits the destination only after the
    /// reverse flight. Navigation elsewhere still cancels immediately and a
    /// missing/scrolled-off anchor falls back to ordinary navigation.
    fn try_close_flow_collection(&mut self,message:ViewSwitchMessage,nav:&Entity<NavigationHistory>,cx:&mut Context<Self>)->bool {
        let Some(collection)=&mut self.flow_collection else{return false;};
        let is_return=message==ViewSwitchMessage::Albums
            || (message==ViewSwitchMessage::Back && nav.read(cx).previous()==Some(ViewSwitchMessage::Albums));
        if !is_return || collection.motion.is_closed(){return false;}
        if !collection.motion.is_open(){return true;}
        let settings=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx);
        let reduced=settings.interface.reduced_motion;
        let bright=settings.interface.motion_style.is_bright();
        if reduced || two_column_enabled(cx) {return false;}
        let from=collection.source_view.read(cx).collection_source(collection.source.album_id,cx);
        let target=match &self.view {LibraryView::Release(release)=>release.read(cx).collection_target(),_=>None};
        let (Some(from),Some(target))=(from,target) else{return false;};
        if !from.can_animate(){return false;}
        collection.source=from;
        if let LibraryView::Release(release)=&self.view {
            let capture=release.read(cx).collection_artwork();
            if capture.for_key(&crate::ui::components::managed_image::ManagedImageKey::Album(from.album_id)).is_some(){
                collection.artwork=capture;
            }
        }
        collection.last_target=Some(target);
        if !collection.motion.begin_close(Instant::now(),bright){return false;}
        collection.close_message=Some(message);
        collection.present_source(true,true,cx);
        if let LibraryView::Release(release)=&self.view{release.update(cx,|release,cx|release.set_collection_morph(true,cx));}
        self.reclaim_focus=true;
        cx.notify();
        true
    }

    fn render_flow_collection(&mut self,window:&mut Window,cx:&mut Context<Self>)->Option<AnyElement>{
        let collection=self.flow_collection.as_mut()?;
        let LibraryView::Release(release)=self.view.clone() else{return None;};
        let reduced=crate::ui::util::reduced_motion_enabled(cx);
        let theme=cx.global::<crate::ui::theme::Theme>();
        let bg=theme.background_primary;
        let dark=0.2126*bg.red+0.7152*bg.green+0.0722*bg.blue<0.5;
        let target=release.read(cx).collection_target();
        // Responsive source follows the same retained Flow entity on resize.
        // During opening preserve the exact click pose unless viewport changed.
        if let Some(source)=collection.source_view.read(cx).collection_source(collection.source.album_id,cx){
            if source.viewport!=collection.source.viewport || source.cover_pixels!=collection.source.cover_pixels {collection.source=source;}
        }
        if let Some(target)=target{collection.last_target=Some(target);}
        let sample=collection.motion.sample(Instant::now(),target.is_some(),reduced||!collection.source.can_animate());
        if sample.closed {
            collection.present_source(false,false,cx);
            if let Some(message)=collection.close_message.take(){
                let nav=cx.global::<Models>().switcher_model.clone();
                let expected=ViewSwitchMessage::Release(collection.source.album_id,None);
                cx.defer(move|cx|{
                    if nav.read(cx).current()==expected {nav.update(cx,|_,cx|cx.emit(message));}
                });
            }
            return Some(div().relative().size_full().overflow_hidden().child(collection.source_view.clone()).into_any_element());
        }

        collection.present_source(true,sample.active,cx);
        // Only toggling this boolean invalidates the detail entity; the root
        // animates a light wrapper, not each individual song row.
        release.update(cx,|release,cx|release.set_collection_morph(sample.active,cx));
        let source_view=collection.source_view.clone();
        let mut base=div().id("collection-flow-host").relative().size_full().overflow_hidden()
            .child(div().absolute().inset_0().child(source_view));
        if sample.active {
            window.request_animation_frame();
            let geometry=collection.source.geometry.mix(collection.last_target.unwrap_or(collection.source.geometry),sample.progress);
            let scrim=rgba(if dark{0x10151986}else{0x13191d5c});
            base=base
                .child(div().absolute().inset_0().bg(scrim).opacity(sample.content_opacity()))
                .child(collection_morph::glass(geometry.surface,dark,sample.progress))
                .child(div().absolute().inset_0().opacity(sample.content_opacity()).child(release.clone()))
                .child(collection_morph::artwork(geometry.artwork,collection.source,&collection.artwork))
                // Occlude both content trees during the flight, but not the
                // app toolbar or floating playback controls.
                .child(div().id("collection-morph-input-shield").absolute().inset_0().occlude());
        } else {
            base=base.child(div().absolute().inset_0().child(release));
        }
        Some(base.into_any_element())
    }

    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let switcher_model = cx.global::<Models>().switcher_model.clone();
            let remember_scroll = cx
                .global::<meliora_settings::SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .remember_scroll_position;
            let scroll_state = if remember_scroll {
                ScrollStateStorage::from_saved(&cx.global::<Models>().library_scroll_offsets)
            } else {
                ScrollStateStorage::default()
            };
            cx.set_global(LibraryScrollHost(cx.entity().downgrade()));
            let initial_message = switcher_model.read(cx).current();
            let view = make_view(&initial_message, cx, &switcher_model, &scroll_state);
            let section = library_section_from_history(switcher_model.read(cx));

            // 这个视图是缓存的，所以只有被显式置脏才重绘：观察它布局依赖的
            // 每一个宽度实体（可拖拽的队列/歌词面板，以及双栏分割）
            let queue_width = cx.global::<Models>().queue_width.clone();
            cx.observe(&queue_width, |_, _, cx| cx.notify()).detach();

            cx.subscribe(
                &switcher_model,
                move |this: &mut Library, m, message, cx| {
                    if this.try_close_flow_collection(*message,&m,cx){
                        super::scroll_checkpoint::schedule(cx);
                        return;
                    }
                    let previous=m.read(cx).current();
                    let candidate=match (&this.view,*message){
                        (LibraryView::Album(album),ViewSwitchMessage::Release(id,None)) if !two_column_enabled(cx) => {
                            let v=album.read(cx).clone();
                            v.take_collection_source(id,cx).map(|source|(album.clone(),source))
                        },
                        _=>None,
                    };
                    let retained_album=this.flow_collection.as_ref().map(|c|c.source_view.clone());
                    // Use the actual preserved entity on return, not a fresh
                    // asynchronous database load. Other routes use make_view.
                    let resolve_view=|dest:&ViewSwitchMessage,cx:&mut App,storage:&ScrollStateStorage|{
                        if *dest==ViewSwitchMessage::Albums&&!two_column_enabled(cx){
                            if let Some(album)=&retained_album{return LibraryView::Album(album.clone());}
                        }
                        make_view(dest,cx,&m,storage)
                    };
                    Self::save_scroll_state(&this.view, &mut this.scroll_state, cx);
                    Self::save_left_flow(&this.view,this.left_view.as_ref(),&mut this.scroll_state,cx);
                    Self::save_collection_flow(this.flow_collection.as_ref(),&mut this.scroll_state,cx);

                    // 如果我们要离开一个偷走了焦点的视图（例如 PlaylistView），
                    // 就安排一次焦点回收，让 Library 的 div 在下一次渲染时重新拿到焦点。
                    if matches!(
                        this.view,
                        LibraryView::Playlist(_) | LibraryView::MyLists(_)
                    ) {
                        this.reclaim_focus = true;
                    }

                    this.view = match message {
                        ViewSwitchMessage::Back => {
                            if let Some(dest) = step_history(&m, cx, NavigationHistory::go_back) {
                                debug!("back → {:?}", dest);
                                resolve_view(&dest,cx,&this.scroll_state)
                            } else {
                                this.view.clone()
                            }
                        }

                        ViewSwitchMessage::Forward => {
                            if let Some(dest) = step_history(&m, cx, NavigationHistory::go_forward)
                            {
                                debug!("forward → {:?}", dest);
                                resolve_view(&dest,cx,&this.scroll_state)
                            } else {
                                this.view.clone()
                            }
                        }

                        ViewSwitchMessage::Refresh => {
                            let current = m.read(cx).current();
                            resolve_view(&current,cx,&this.scroll_state)
                        }

                        _ => {
                            let navigated = m.update(cx, |history, cx| {
                                let navigated = history.navigate(*message);
                                cx.notify();
                                navigated
                            });

                            // 重新导航到当前页面是空操作，而为它重建视图会丢掉
                            // 该页面持有的、不在滚动状态里的一切。
                            if navigated {
                                resolve_view(message,cx,&this.scroll_state)
                            } else {
                                this.view.clone()
                            }
                        }
                    };

                    let destination=m.read(cx).current();
                    if destination!=previous || *message==ViewSwitchMessage::Refresh {
                        // A finished reverse already painted the returned
                        // source at full opacity. Never remount a fade over it.
                        this.suppress_fade_for_current=destination==ViewSwitchMessage::Albums && retained_album.is_some();
                        // Collection ownership never survives an unrelated route.
                        this.cancel_flow_collection(cx);
                        if let (Some((source_view,source)),LibraryView::Release(release))=(candidate,&this.view){
                            if destination==ViewSwitchMessage::Release(source.album_id,None) {
                                let settings=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx);
                                let reduced=settings.interface.reduced_motion || !source.can_animate();
                                let bright=settings.interface.motion_style.is_bright();
                                let artwork=source_view.read(cx).collection_artwork(cx).unwrap_or_default();
                                let collection=FlowCollection{source_view,source,artwork,
                                    motion:collection_morph::Motion::new(Instant::now(),reduced,bright),
                                    last_target:None,close_message:None};
                                collection.present_source(true,!reduced,cx);
                                release.update(cx,|release,cx|{
                                    release.set_collection_fallback(collection.artwork.clone(),cx);
                                    release.set_collection_morph(!reduced,cx);
                                });
                                this.flow_collection=Some(collection);
                                this.reclaim_focus=true;
                            }
                        }
                        let is_detail_route = matches!(
                            destination,
                            ViewSwitchMessage::Playlist(_)
                                | ViewSwitchMessage::Artist(_)
                                | ViewSwitchMessage::Release(_, _)
                        ) || {
                            #[cfg(feature = "online_sources")]
                            {
                                matches!(destination, ViewSwitchMessage::OnlineCollection(_, _))
                            }
                            #[cfg(not(feature = "online_sources"))]
                            {
                                false
                            }
                        };
                        if !is_detail_route {
                            collection_morph::cancel_grid_cover_morph(cx);
                            let route_artwork = cx.global::<Models>().route_artwork.clone();
                            if route_artwork.read(cx).is_some() {
                                route_artwork.write(cx, None);
                            }
                        } else if this.flow_collection.is_none() {
                            if let ViewSwitchMessage::Release(album_id, _) = destination {
                                let key = crate::ui::components::managed_image::ManagedImageKey::Album(album_id);
                                let route_artwork = cx.global::<Models>().route_artwork.clone();
                                if route_artwork.read(cx).as_ref() != Some(&key) {
                                    route_artwork.write(cx, Some(key));
                                }
                            }
                            if collection_morph::activate_grid_cover_morph(destination, cx) {
                                this.suppress_fade_for_current = true;
                            }
                        } else {
                            collection_morph::cancel_grid_cover_morph(cx);
                        }
                    }
                    this.sync_visible_views(&m, cx);
                    if destination!=previous || *message==ViewSwitchMessage::Refresh {
                        super::scroll_checkpoint::schedule(cx);
                    }
                    cx.notify();
                },
            )
            .detach();

            cx.observe(&switcher_model, |this: &mut Library, nav, cx| {
                if let LibraryView::MyLists(view) = &this.view {
                    let filter = nav
                        .read(cx)
                        .route_filter(ViewSwitchMessage::MyLists)
                        .to_owned();
                    view.update(cx, |view, cx| view.set_filter_text(filter, cx));
                }
            })
            .detach();

            let split_width_entities: Vec<Entity<Pixels>> = cx
                .global::<Models>()
                .split_widths
                .values()
                .cloned()
                .collect();
            for sw in split_width_entities {
                cx.observe(&sw, |_, _, cx| cx.notify()).detach();
            }

            let focus_handle = cx.focus_handle();

            cx.register_command(
                CommandSpec::new(
                    ("playlist::import", 0),
                    Some(CommandCategory::Playlist),
                    tr!("ACTION_IMPORT_PLAYLIST", "Import M3U Playlist"),
                    Import,
                )
                .focus_handle(focus_handle.clone()),
            );

            cx.register_command(
                CommandSpec::new(
                    ("library::go_back", 0),
                    Some(CommandCategory::Library),
                    tr!("ACTION_GO_BACK", "Go Back"),
                    NavigateBack,
                )
                .focus_handle(focus_handle.clone()),
            );

            cx.register_command(
                CommandSpec::new(
                    ("library::go_forward", 0),
                    Some(CommandCategory::Library),
                    tr!("ACTION_GO_FORWARD", "Go Forward"),
                    NavigateForward,
                )
                .focus_handle(focus_handle.clone()),
            );

            cx.register_command(
                CommandSpec::new(
                    ("library::close_detail_view", 0),
                    Some(CommandCategory::Library),
                    tr!("ACTION_CLOSE_DETAIL_VIEW", "Close Detail View"),
                    EscapeBack,
                )
                .focus_handle(focus_handle.clone()),
            );

            cx.on_release(move |_, cx| {
                cx.unregister_command(("playlist::import", 0));
                cx.unregister_command(("library::go_back", 0));
                cx.unregister_command(("library::go_forward", 0));
                cx.unregister_command(("library::close_detail_view", 0));
            })
            .detach();

            let show_update_playlist = cx.new(|_| false);

            App::on_action(cx, {
                let show_update_playlist = show_update_playlist.clone();
                move |_: &Import, cx| {
                    show_update_playlist.update(cx, |v, cx| {
                        *v = true;
                        cx.notify();
                    })
                }
            });

            let settings = cx
                .global::<meliora_settings::SettingsGlobal>()
                .model
                .clone();
            cx.observe(&settings, {
                let switcher_model = switcher_model.clone();
                move |this: &mut Library, changed, cx| {
                    let remember = changed.read(cx).interface.remember_scroll_position;
                    let new_album_layout=changed.read(cx).interface.album_layout;
                    if this.album_layout!=new_album_layout || two_column_enabled(cx) || (this.remember_scroll&&!remember) {
                        if remember {Self::save_collection_flow(this.flow_collection.as_ref(),&mut this.scroll_state,cx);}
                        this.cancel_flow_collection(cx);
                    }
                    if this.remember_scroll && !remember {
                        this.scroll_state = ScrollStateStorage::default();
                        let route = switcher_model.read(cx).current();
                        // Native Flow already observes this setting and resets
                        // its selected index to 0 like LibraryPage.qml.
                        if !matches!(&this.view,LibraryView::Album(album) if album.read(cx).is_flow()) {
                            this.view = make_view(&route, cx, &switcher_model, &this.scroll_state);
                            this.left_view = None;
                            this.right_view = None;
                        }
                    }
                    let album_layout=changed.read(cx).interface.album_layout;
                    if this.album_layout!=album_layout {
                        if remember {
                            Library::save_scroll_state(&this.view,&mut this.scroll_state,cx);
                            Library::save_left_flow(&this.view,this.left_view.as_ref(),&mut this.scroll_state,cx);
                        }
                        this.album_layout=album_layout;
                        let route=switcher_model.read(cx).current();
                        this.view=make_view(&route,cx,&switcher_model,&this.scroll_state);
                        this.left_view=None;
                        this.right_view=None;
                    }
                    this.remember_scroll = remember;
                    this.sync_visible_views(&switcher_model, cx);
                    cx.notify();
                }
            })
            .detach();

            let mut library = Library {
                view,
                flow_collection:None,
                suppress_fade_for_current:false,
                library_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
                left_view: None,
                right_view: None,
                section,
                update_playlist: UpdatePlaylist::new(cx, show_update_playlist),
                focus_handle,
                scroll_state,
                reclaim_focus: true,
                remember_scroll,
                album_layout:settings.read(cx).interface.album_layout,
                _focus_lost_sub: None,
            };
            library.sync_visible_views(&switcher_model, cx);
            library
        })
    }
}

/// 每个变体的稳定键，用于在导航变化时重新触发切换视图的淡入。
fn library_view_key(view: &LibraryView) -> &'static str {
    match view {
        LibraryView::Album(_) => "album",
        LibraryView::Tracks(_) => "tracks",
        LibraryView::Release(_) => "release",
        LibraryView::Playlist(_) => "playlist",
        LibraryView::MyLists(_) => "my-lists",
        LibraryView::Artists(_) => "artists",
        LibraryView::ArtistDetail(_) => "artist",
        LibraryView::Files(_) => "files",
        #[cfg(feature = "online_sources")]
        LibraryView::OnlineCatalog(_) => "online_catalog",
        #[cfg(feature = "online_sources")]
        LibraryView::Radio(_) => "radio",
        #[cfg(feature = "online_sources")]
        LibraryView::OnlinePlaylists(_) => "online-playlists",
        #[cfg(feature = "kugou")]
        LibraryView::KugouPlaylists(_) => "kugou-playlists",
        #[cfg(feature = "kugou")]
        LibraryView::KugouRanks(_) => "kugou-ranks",
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Library);
        if self._focus_lost_sub.is_none() {
            self._focus_lost_sub = Some(cx.on_focus_lost(window, |this, window, _cx| {
                // MyLists exposes a route filter in the header and a real
                // name editor. Do not steal focus from those controls.
                #[cfg(feature = "online_sources")]
                if matches!(this.view, LibraryView::OnlineCatalog(_) | LibraryView::Radio(_) | LibraryView::OnlinePlaylists(_)) { return; }
                if !matches!(this.view, LibraryView::MyLists(_) | LibraryView::Album(_)) {
                    this.focus_handle.focus(window, _cx);
                }
            }));
        }
        if self.reclaim_focus {
            self.reclaim_focus = false;
            self.focus_handle.focus(window, cx);
        }
        let settings = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx);
        let full_width = settings.interface.effective_full_width();
        let two_column = settings.interface.two_column_library;
        let flow_content=if !two_column {self.render_flow_collection(window,cx)}else{None};

        fn render_library_view(view: &LibraryView) -> AnyElement {
            match view {
                LibraryView::Album(v) => v.clone().into_any_element(),
                LibraryView::Tracks(v) => v.clone().into_any_element(),
                LibraryView::Release(v) => v.clone().into_any_element(),
                LibraryView::Playlist(v) => v.clone().into_any_element(),
                LibraryView::MyLists(v) => v.clone().into_any_element(),
                LibraryView::Artists(v) => v.clone().into_any_element(),
                LibraryView::ArtistDetail(v) => v.clone().into_any_element(),
                LibraryView::Files(v) => v.clone().into_any_element(),
                #[cfg(feature = "online_sources")]
                LibraryView::OnlineCatalog(v) => v.clone().into_any_element(),
                #[cfg(feature = "online_sources")]
                LibraryView::Radio(v) => v.clone().into_any_element(),
                #[cfg(feature = "online_sources")]
                LibraryView::OnlinePlaylists(v) => v.clone().into_any_element(),
                #[cfg(feature = "kugou")]
                LibraryView::KugouPlaylists(v) => v.clone().into_any_element(),
                #[cfg(feature = "kugou")]
                LibraryView::KugouRanks(v) => v.clone().into_any_element(),
            }
        }

        let single_column = |view: &LibraryView| {
            #[cfg(feature = "online_sources")]
            if matches!(view, LibraryView::OnlineCatalog(_) | LibraryView::Radio(_) | LibraryView::OnlinePlaylists(_)) { return div().size_full().overflow_hidden().child(render_library_view(view)).into_any_element(); }
            div()
                .w_full()
                .when(
                    !full_width
                        && !matches!(view, LibraryView::Album(album) if album.read(cx).is_flow())
                        && !matches!(
                            view,
                            LibraryView::MyLists(_)
                                | LibraryView::Playlist(_)
                                | LibraryView::ArtistDetail(_)
                        ),
                    capped_table_width,
                )
                .h_full()
                .flex()
                .flex_col()
                .flex_shrink(1.0)
                .mr_auto()
                .overflow_hidden()
                .child(render_library_view(view))
                .into_any_element()
        };

        let has_flow_content=flow_content.is_some();
        let content = if let Some(flow)=flow_content{flow}
        else if let (true, Some(left), Some(right)) = (
            two_column,
            self.left_view.as_ref(),
            self.right_view.as_ref(),
        ) {
            // 双栏
            let key = left.split_key();
            let split_widths = &cx.global::<Models>().split_widths;
            let split_width_model = split_widths
                .get(key)
                .unwrap_or_else(|| split_widths.get("albums").unwrap())
                .clone();

            div()
                .w_full()
                .h_full()
                .flex()
                .flex_shrink(1.0)
                .mr_auto()
                .overflow_hidden()
                .child(
                    resizable("split-resizable", split_width_model, ResizeEdge::Right)
                        .percent_mode()
                        .border_width(px(2.0))
                        .min_size(px(0.10))
                        .max_size(px(0.80))
                        .default_size(DEFAULT_SPLIT_FRACTION)
                        .h_full()
                        .child(
                            div()
                                .w_full()
                                .h_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(render_library_view(left)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(render_library_view(right)),
                )
                .into_any_element()
        } else if two_column {
            // 单栏——双栏模式，但详情视图不可用
            single_column(self.left_view.as_ref().unwrap_or(&self.view))
        } else {
            // 单栏——双栏模式已关闭
            single_column(&self.view)
        };

        // 每次切换视图都把整个库区域淡入。以当前视图种类为键，于是每次导航都会
        // 重跑这个「每个键只播一次」的挂载动画。
        let view_key = self
            .right_view
            .as_ref()
            .map(library_view_key)
            .unwrap_or_else(|| library_view_key(self.left_view.as_ref().unwrap_or(&self.view)));

        let current_route = cx.global::<Models>().switcher_model.read(cx).current();
        let grid_morph = if !has_flow_content && !two_column {
            collection_morph::render_grid_cover_morph(
                current_route,
                self.library_bounds.get(),
                window,
                cx,
            )
        } else {
            None
        };
        let (grid_content_opacity, grid_flight_overlay) = match grid_morph {
            Some((op, overlay)) => (Some(op), Some(overlay)),
            None => (None, None),
        };

        let content_base=div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .when_some(grid_content_opacity, |d, op| d.opacity(op))
            .child(content);
        let content=if has_flow_content || grid_content_opacity.is_some() || self.suppress_fade_for_current || crate::ui::util::reduced_motion_enabled(cx){
            content_base.into_any_element()
        } else {
            content_base.with_animation(
                ElementId::from((ElementId::from("library-view-fade"),SharedString::from(view_key))),
                Animation::new(Duration::from_millis(180)).with_easing(ease_in_out),
                |this,delta|this.opacity(delta),
            ).into_any_element()
        };

        div()
            .id("library")
            .track_focus(&self.focus_handle)
            // 库内容是切换多种视图的顶层区域，不预设表格/网格语义。
            .role(gpui::Role::Region)
            .key_context("Library")
            .on_action(cx.listener(|this, _: &EscapeBack, _, cx| {
                let switcher = cx.global::<Models>().switcher_model.clone();
                let current = switcher.read(cx).current();

                let parent = match current {
                    ViewSwitchMessage::Release(album_id, _) => {
                        if this.section == LibrarySection::Artists {
                            let artists = cx.artist_ids_for_album(album_id).ok();
                            let parent_artist = match switcher.read(cx).previous() {
                                Some(ViewSwitchMessage::Artist(id))
                                    if artists.as_ref().is_some_and(|list| {
                                        list.iter().any(|(aid, _)| *aid == id)
                                    }) =>
                                {
                                    Some(id)
                                }
                                _ => artists.and_then(|list| list.first().map(|a| a.0)),
                            };
                            parent_artist.map(ViewSwitchMessage::Artist)
                        } else {
                            Some(ViewSwitchMessage::Albums)
                        }
                    }
                    ViewSwitchMessage::Artist(_) => Some(ViewSwitchMessage::Artists),
                    _ => None, // 已在顶层
                };

                if let Some(dest) = parent {
                    // 若上一条历史就是父页面，则走后退，
                    // 而不是新建一条历史条目。
                    let msg = if switcher.read(cx).previous() == Some(dest) {
                        ViewSwitchMessage::Back
                    } else {
                        dest
                    };
                    switcher.update(cx, |_, cx| {
                        cx.emit(msg);
                    });
                }
            }))
            .on_action(cx.listener(|_, _: &NavigateBack, _, cx| {
                let switcher = cx.global::<Models>().switcher_model.clone();
                switcher.update(cx, |_, cx| {
                    cx.emit(ViewSwitchMessage::Back);
                });
            }))
            .on_action(cx.listener(|_, _: &NavigateForward, _, cx| {
                let switcher = cx.global::<Models>().switcher_model.clone();
                switcher.update(cx, |_, cx| {
                    cx.emit(ViewSwitchMessage::Forward);
                });
            }))
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                |_, _, cx| {
                    let switcher = cx.global::<Models>().switcher_model.clone();
                    switcher.update(cx, |_, cx| {
                        cx.emit(ViewSwitchMessage::Back);
                    });
                },
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                |_, _, cx| {
                    let switcher = cx.global::<Models>().switcher_model.clone();
                    switcher.update(cx, |_, cx| {
                        cx.emit(ViewSwitchMessage::Forward);
                    });
                },
            )
            .w_full()
            .h_full()
            .flex()
            .flex_shrink(1.0)
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .relative()
            .capture_key_down(|event,_,cx|{
                if matches!(event.keystroke.key.as_str(),"up"|"down"|"left"|"right"|"pageup"|"pagedown"|"home"|"end"){
                    super::scroll_checkpoint::schedule(cx);
                }
            })
            .child(content)
            .when_some(grid_flight_overlay, |d, overlay| d.child(overlay))
            .child({
                let lib_bounds = self.library_bounds.clone();
                canvas(|_,_,_|(),move |bounds,_,window,_|{
                    lib_bounds.set(Some(bounds));
                    window.on_mouse_event(move |event:&ScrollWheelEvent,phase,_,cx|{
                        if phase==DispatchPhase::Capture && bounds.contains(&event.position) {
                            super::scroll_checkpoint::schedule(cx);
                        }
                    });
                    window.on_mouse_event(move |event:&MouseMoveEvent,phase,_,cx|{
                        if phase==DispatchPhase::Capture && event.pressed_button==Some(MouseButton::Left)
                            && bounds.contains(&event.position) {
                            super::scroll_checkpoint::schedule(cx);
                        }
                    });
                    window.on_mouse_event(move |event:&MouseUpEvent,phase,_,cx|{
                        if phase==DispatchPhase::Capture && event.button==MouseButton::Left {
                            super::scroll_checkpoint::schedule(cx);
                        }
                    });
                }).absolute().inset_0()
            })
            .child(self.update_playlist.clone())
    }
}

/// 三张顶层表在同一批扫描事件上刷新；三者共用一个观察者。
pub(crate) fn observe_scan_for_table<
    V: 'static,
    T: crate::ui::components::table::table_data::TableData<C> + 'static,
    C: crate::ui::components::table::table_data::Column + 'static,
>(
    cx: &mut Context<V>,
    state: &Entity<ScanEvent>,
    table: Entity<crate::ui::components::table::Table<T, C>>,
) {
    let table_for_availability = table.clone();
    cx.observe(state, move |_, e, cx| {
        // 只在扫描完成时刷新：TableEvent::NewRows 走 `Table::reload_rows`，
        // 它带代际守卫地在运行时上派生重查询（UI 线程只换行 Arc；见
        // `table rows loaded` 的 elapsed_ms 日志）。*进度*上刷新仍然保持禁用：
        // 扫描中途行集频繁变动，每次换 Arc 都会清空所有缓存的行视图。
        // ScanProgress 仍通过它自己的订阅者喂进度 UI。
        let should_refresh = e.read(cx).is_complete_with_changes();
        if should_refresh {
            table.update(cx, |_, cx| {
                cx.emit(crate::ui::components::table::TableEvent::NewRows)
            });
        }
    })
    .detach();

    // 在可用性快照落地（启动）之前构建的行会报「不可用」；等最后一份到达时
    // 精确刷新一次。之后的落地都与上面那次扫描完成刷新重合。
    let album_snapshot = cx
        .global::<crate::ui::models::Models>()
        .available_albums
        .clone();
    let artist_snapshot = cx
        .global::<crate::ui::models::Models>()
        .available_artists
        .clone();
    let announced = std::rc::Rc::new(std::cell::Cell::new(false));
    for slot in [album_snapshot.clone(), artist_snapshot.clone()] {
        let announced = announced.clone();
        let album_snapshot = album_snapshot.clone();
        let artist_snapshot = artist_snapshot.clone();
        let table = table_for_availability.clone();
        cx.observe(&slot, move |_, _, cx| {
            if announced.get()
                || album_snapshot.read(cx).is_none()
                || artist_snapshot.read(cx).is_none()
            {
                return;
            }
            announced.set(true);
            table.update(cx, |_, cx| {
                cx.emit(crate::ui::components::table::TableEvent::NewRows)
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod flow_scroll_storage_tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn cover_flow_index_is_not_grid_scroll_pixels(){
        let saved=std::collections::HashMap::from([("albums".to_string(),-428.0),("album-flow".to_string(),13.)]);
        let state=ScrollStateStorage::from_saved(&saved);
        assert_eq!(state.flow_album_index,Some(13));
        assert_eq!(state.scroll_offsets.get(&ViewSwitchMessage::Albums),Some(&-428.));
        assert_eq!(state.persisted(),saved);
        let invalid=std::collections::HashMap::from([("album-flow".into(),f32::NAN)]);
        assert_eq!(ScrollStateStorage::from_saved(&invalid).flow_album_index,None);
    }
}
