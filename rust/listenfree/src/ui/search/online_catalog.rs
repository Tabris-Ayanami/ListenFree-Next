//! Original Discover/Search/Collection routes. Search/collection playback
//! requires an explicitly reconnected, generation-bound Windows LX source.
//! Search and collection metadata use the selected provider account if present.
//! Downloads and authorized audio remain separate.
//! Discover refresh mirrors the original fixed public metadata endpoints.
use super::listenfree_collection_results::*;
use meliora_ui_core::navigation::OnlineCollectionKind;
use meliora_ui_core::route_filter::{FilterText,RouteFilterIndex};
use super::listenfree_discover::*;
use super::listenfree_online_toolbar::{
    ListenFreeOnlineSearchFooter, ListenFreeOnlineSearchToolbars, OnlineSearchToolbarEvent,
    OnlineSearchToolbarState, PlatformNameStyle, SearchCategory, SearchLocale, SearchPlatform,
};
use super::listenfree_song_context::{
    ListenFreeSongContextMenu, ProviderId as SongProviderId, SongContextCapabilities,
    ActionCapability, MenuMotionConfig, SongContextCommand, SongContextEvent,
    SongContextLocale, SongContextSnapshot, SongContextTarget, SongContextTheme, SongTrackFlags,
    TrackStableId,
};
use crate::ui::{
    library::{
        EscapeBack, ViewSwitchMessage,
        context_menus::batch::{BatchContextMenuData, BatchMenuOverlay},
        saved_catalog::{self, SavedCatalog, SavedKey},
    },
    models::Models,
    theme::Theme,
};
use meliora_ui_core::selection::{
    TrackSelectionState, is_primary_modifier, should_activate_double_click,
};
use gpui::{prelude::FluentBuilder, *};
use meliora_core::online_sources::catalog_search::{
    self, CatalogCategory, CatalogDetail, CatalogError, CatalogHome, CatalogItem, CatalogProvider,
    HomeCollection, PAGE_SIZE,
};
use meliora_settings::SettingsGlobal;
use meliora_library::search_history::{self,Command as HistoryCommand,Update as HistoryUpdate};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc, time::Instant};

#[derive(Clone)]
struct CatalogHost(Entity<OnlineCatalog>);
impl Global for CatalogHost {}
pub(crate) fn host(cx: &mut App) -> Entity<OnlineCatalog> {
    if let Some(host) = cx.try_global::<CatalogHost>() {
        return host.0.clone();
    }
    let entity = cx.new(OnlineCatalog::new);
    entity.update(cx, |this, cx| this.on_route(cx));
    cx.set_global(CatalogHost(entity.clone()));
    entity
}
/// The original source manager explicitly notifies the retained Discover
/// snapshot; a mere window redraw would not change child capabilities.
pub(crate) fn refresh_source_capabilities(cx: &mut App) {
    if let Some(host) = cx.try_global::<CatalogHost>().map(|h| h.0.clone()) {
        host.update(cx, |this, cx| {
            this.home_generation = this.home_generation.wrapping_add(1);
            this.sync(cx);
        });
    }
}
/// A successful login or a logout attempt invalidates retained metadata
/// from that account immediately, not only the next network call. Never
/// issue a new query implicitly from an account settings action.
pub(crate) fn invalidate_account_catalog(provider: meliora_core::online_sources::account::Provider, cx: &mut App) {
    use meliora_core::online_sources::account::Provider;
    if provider==Provider::Bilibili {
        crate::ui::lyrics::bili_capability_changed(cx);
        if let Some(playback)=cx.try_global::<meliora_playback::interface::PlaybackInterface>() {
            playback.source_authorization_changed();
        }
    }
    let provider = match provider {
        Provider::Netease => CatalogProvider::Netease,
        Provider::Bilibili => CatalogProvider::Bilibili,
    };
    if let Some(host) = cx.try_global::<CatalogHost>().map(|h| h.0.clone()) {
        host.update(cx, |this, cx| this.invalidate_provider_metadata(provider, cx));
    }
}
pub(crate) fn open_collection(item: CatalogItem, cx: &mut App) {
    host(cx).update(cx, |h, cx| h.open_detail(item, cx));
}
/// A saved reference is a current catalog identity, never a cached track list.
pub(crate) fn open_saved_collection(key: SavedKey, cx: &mut App) {
    if cx.global::<Models>().switcher_model.read(cx).current() != ViewSwitchMessage::MyLists {
        return;
    }
    let Some(item) = saved_catalog::host(cx).read(cx).item(&key) else { return; };
    host(cx).update(cx, |this,cx| {
        if item.provider == CatalogProvider::Bilibili && !this.state.bilibili_enabled {
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                localized(language(cx), "请先启用 B 站来源", "Enable Bilibili first").into()));
            return;
        }
        if let Some((&id,entry)) = this.details.iter_mut().find(|(_,entry)| {
            SavedKey::from_item(&entry.item).as_ref() == Some(&key)
        }) {
            if this.detail_request.as_ref().is_some_and(|(current,_,_)| *current==id) {
                if let Some((_,_,task)) = this.detail_request.take() { task.abort(); }
            }
            entry.result=None;
            entry.clear_filter_data();
            entry.item=item.clone();
        }
        this.open_detail(item,cx);
    });
}
fn is_online_search_route(route:ViewSwitchMessage)->bool{
    matches!(route,ViewSwitchMessage::OnlineDiscover|ViewSwitchMessage::OnlineSearch|ViewSwitchMessage::OnlinePlaylists)
}
pub(crate) fn is_scope(cx: &App) -> bool {
    is_online_search_route(cx.global::<Models>().switcher_model.read(cx).current())
}
/// Cheap current provider snapshot, no lazy host creation or network request.
pub(crate) fn suggestion_provider(cx:&App)->Option<CatalogProvider>{
    if !is_scope(cx){return None;}
    let platform = if crate::ui::library::online_playlist_host::is_scope(cx) {
        crate::ui::library::online_playlist_host::search_platform(cx)
    } else {
        cx.try_global::<CatalogHost>().map(|h|h.0.read(cx).state.platform).unwrap_or_default()
    };
    match platform {
        SearchPlatform::Kw=>Some(CatalogProvider::Kuwo),
        SearchPlatform::Kg=>Some(CatalogProvider::Kugou),
        SearchPlatform::Mg=>Some(CatalogProvider::Migu),
        SearchPlatform::Tx => Some(CatalogProvider::Tencent),
        SearchPlatform::Wy=>Some(CatalogProvider::Netease),
        _=>None,
    }
}
pub(crate) fn current_query(cx: &App) -> Option<String> {
    cx.try_global::<CatalogHost>()
        .map(|host| host.0.read(cx).query.clone())
}
// AppShell.qml:419–449. A directory search is a single request on the
// selected platform. Local playlist details remain private route filters.
fn search_destination(route: ViewSwitchMessage, previous: Option<ViewSwitchMessage>,
                      query: &str) -> Option<ViewSwitchMessage> {
    use ViewSwitchMessage::{Back, OnlinePlaylists, OnlineSearch};
    if !is_online_search_route(route) { return None; }
    if query.trim().is_empty() {
        return (route == OnlineSearch && previous == Some(OnlinePlaylists)).then_some(Back);
    }
    Some(OnlineSearch)
}

pub(crate) fn submit(query: &str, cx: &mut App) {
    let nav = cx.global::<Models>().switcher_model.clone();
    let route = nav.read(cx).current();
    let query = query.trim();
    let Some(destination) = search_destination(route, nav.read(cx).previous(), query) else { return; };
    let playlist = (route == ViewSwitchMessage::OnlinePlaylists)
        .then(|| crate::ui::library::online_playlist_host::search_platform(cx));
    host(cx).update(cx, |this, cx| {
        if let Some(platform) = playlist {
            this.state.platform = platform;
            this.state.category = SearchCategory::Playlists;
        }
        // request() cancels the old generation and skips I/O for an empty query.
        this.submit(query, cx);
    });
    nav.update(cx, |_, cx| cx.emit(destination));
}

fn search_provider_hint(query:&str)->Option<SearchPlatform>{
    let url=url::Url::parse(query).ok()?;
    if !matches!(url.scheme(),"http"|"https") || !url.username().is_empty() || url.password().is_some()
        || url.port().is_some(){return None;}
    match url.host_str()?{
        "music.163.com"=>Some(SearchPlatform::Wy),
        "y.qq.com" | "music.qq.com" => Some(SearchPlatform::Tx),
        "kuwo.cn"|"www.kuwo.cn"|"m.kuwo.cn"=>Some(SearchPlatform::Kw),
        "www.kugou.com"|"m.kugou.com"=>Some(SearchPlatform::Kg),
        "music.migu.cn"|"www.migu.cn"=>Some(SearchPlatform::Mg),
        _=>None,
    }
}
#[cfg(test)]
mod history_provider_tests {
    use super::{search_destination,ViewSwitchMessage};
    #[test]
    fn playlist_directory_search_returns_without_uploading_local_filters() {
        use ViewSwitchMessage::{OnlinePlaylists, OnlineSearch, OnlineDiscover, Back, Playlist, MyLists};
        use meliora_ui_core::navigation::NavigationHistory;
        let mut nav = NavigationHistory::new(OnlinePlaylists);
        let submit = |nav: &NavigationHistory, text| search_destination(nav.current(), nav.previous(), text);
        assert_eq!(submit(&nav, "  "), None);
        assert!(nav.navigate(submit(&nav, "sample").unwrap()));
        assert_eq!(nav.current(), OnlineSearch);
        assert!(!nav.navigate(submit(&nav, "another").unwrap()));
        assert_eq!(submit(&nav, " "), Some(Back));
        assert_eq!(nav.go_back(), Some(OnlinePlaylists));
        assert_eq!(search_destination(OnlineSearch, Some(OnlineDiscover), ""), None);
        assert_eq!(search_destination(Playlist(12), None, "local"), None);
        assert_eq!(search_destination(MyLists, None, "local"), None);
    }

    use super::{search_provider_hint,SearchPlatform};
    #[test]
    fn pasted_service_link_uses_exact_original_provider(){
        assert_eq!(search_provider_hint("https://music.163.com/#/playlist?id=123"),Some(SearchPlatform::Wy));
        assert_eq!(search_provider_hint("https://www.kuwo.cn/playlist_detail/42"),Some(SearchPlatform::Kw));
        assert_eq!(search_provider_hint("https://music.migu.cn/playlist/42"),Some(SearchPlatform::Mg));
        assert_eq!(search_provider_hint("https://www.kugou.com/playlist/42"),Some(SearchPlatform::Kg));
        assert_eq!(search_provider_hint("https://music.migu.cn.evil.invalid/playlist/42"),None);
        assert_eq!(search_provider_hint("https://music.163.com.other.invalid/"),None);
        assert_eq!(search_provider_hint("https://user@music.163.com/"),None);
        assert_eq!(search_provider_hint("ordinary search"),None);
        assert_eq!(search_provider_hint("https://y.qq.com/n/ryqq/playlist/42"),Some(SearchPlatform::Tx));
        assert_eq!(search_provider_hint("https://y.qq.com.evil.invalid/playlist/42"),None);
    }
}

fn language(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh")
}
fn localized(zh: bool, a: &'static str, b: &'static str) -> &'static str {
    if zh { a } else { b }
}

fn source_playback_available(provider:CatalogProvider,cx:&App)->bool {
    crate::ui::library::mixed_catalog::playback_available(provider,cx)
}
fn catalog_menu_capabilities(locale: SongContextLocale, provider: CatalogProvider, identity_ready: bool, cx:&App) -> SongContextCapabilities {
    let mut capabilities = SongContextCapabilities::online_metadata_only(locale);
    capabilities.favorite = ActionCapability::Enabled;
    capabilities.add_to_playlist = ActionCapability::Enabled;
    if identity_ready && crate::ui::downloads::can_request(provider,cx){capabilities.download=ActionCapability::Enabled;}
    if identity_ready && source_playback_available(provider,cx) {
        capabilities.play_now = ActionCapability::Enabled;
        capabilities.play_next = ActionCapability::Enabled;
        capabilities.add_to_queue = ActionCapability::Enabled;
    }
    capabilities
}

/// "Play all" must never silently replace the queue with a truncated
/// provider page. Single-row playback remains available for verified rows.
fn collection_complete(detail: &CatalogDetail) -> bool {
    !detail.tracks.is_empty()
        && detail.collection.category != CatalogCategory::Songs
        && detail.total.or(detail.collection.count).is_none_or(|n| n <= detail.tracks.len() as u64)
}
fn collection_queue_items(
    detail: &CatalogDetail,
    selection: &meliora_core::source_store::SourceSelection,
    quality: meliora_core::online_sources::lx_resolver::LxQuality,
) -> Option<Vec<meliora_playback::queue::QueueItemData>> {
    use meliora_core::online_sources::lx_resolver::AuthorizedLxTrack;
    use meliora_playback::queue::QueueItemData;
    if !collection_complete(detail) { return None; }
    detail.tracks.iter().map(|row| {
        if row.provider != detail.collection.provider || row.category != CatalogCategory::Songs { return None; }
        let identity = AuthorizedLxTrack::from_catalog(selection.clone(), row, quality).ok()?;
        QueueItemData::from_authorized_catalog(identity, row).ok()
    }).collect()
}

type CoverMap = Rc<RefCell<BTreeMap<String, String>>>;
fn art_key(item: &CatalogItem) -> Option<String> {
    let url = item.artwork.as_deref()?;
    catalog_search::catalog_cover_url(url)?;
    let domain = match item.category {
        CatalogCategory::Songs => "song",
        CatalogCategory::Albums => "album",
        CatalogCategory::Playlists => "playlist",
    };
    Some(format!("{}:{domain}:{}", item.provider.id(), item.id))
}
pub(crate) fn render_catalog_cover(id: &str, url: &str, size: f32, radius: f32, thumb: u32) -> AnyElement {
    use crate::ui::components::managed_image::{ManagedImageKey, managed_image};
    managed_image(
        ElementId::Name(id.to_owned().into()),
        ManagedImageKey::CatalogCover(url.to_owned().into()),
    )
    .size(px(size))
    .rounded(px(radius))
    .thumb_max(thumb.clamp(72, 640))
    .object_fit(ObjectFit::Cover)
    .into_any_element()
}

fn discover_rows<'a>(home: Option<&'a CatalogHome>, context: &DiscoverTrackContext) -> &'a [CatalogItem] {
        let Some(home) = home else { return &[] };
        match context {
            DiscoverTrackContext::DailyRecommendations => home.daily.as_ref().ok()
                .map(|(rows, _)| rows.as_slice()).unwrap_or(&[]),
            DiscoverTrackContext::ChartPreview { chart_id } if chart_id.kind == DiscoverCollectionKind::Chart
                && chart_id.provider.as_str() == CatalogProvider::Netease.id() => home.previews.iter()
                .filter_map(|p| p.as_ref().ok()).find(|p| p.collection.provider == CatalogProvider::Netease
                    && p.collection.id == chart_id.id).map(|p| p.tracks.as_slice()).unwrap_or(&[]),
            _ => &[],
        }
}


#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum DetailSortColumn { Title, Album, Duration }
#[derive(Debug,Clone,Copy,Default,PartialEq,Eq)]
struct DetailSort(Option<(DetailSortColumn,bool)>);
impl DetailSort{
    fn cycle(&mut self,column:DetailSortColumn){
        self.0=match self.0{
            Some((c,false)) if c==column=>Some((column,true)),
            Some((c,true)) if c==column=>None,
            _=>Some((column,false)),
        };
    }
    fn label(self,column:DetailSortColumn,label:&str)->String{
        match self.0{
            Some((c,false)) if c==column=>format!("{label}  ↑"),
            Some((c,true)) if c==column=>format!("{label}  ↓"),
            _=>label.into(),
        }
    }
    fn order(self,selected:&mut [usize],rows:&[CatalogItem]){
        use std::cmp::Reverse;
        let Some((column,desc))=self.0 else{return;};
        match column{
            DetailSortColumn::Title=>if desc{selected.sort_by_cached_key(|&i|Reverse(rows[i].title.to_lowercase()))}else{selected.sort_by_cached_key(|&i|rows[i].title.to_lowercase())},
            DetailSortColumn::Album=>if desc{selected.sort_by_cached_key(|&i|Reverse(rows[i].album.to_lowercase()))}else{selected.sort_by_cached_key(|&i|rows[i].album.to_lowercase())},
            DetailSortColumn::Duration=>if desc{selected.sort_by_key(|&i|Reverse(rows[i].duration_ms.unwrap_or_default()))}else{selected.sort_by_key(|&i|rows[i].duration_ms.unwrap_or_default())},
        }
    }
}
/// Stable provider/category identity, never a session route serial, title,
/// query, URL or private account data. Hashing keeps the checkpoint opaque.
fn collection_scroll_key(item:&CatalogItem)->String{
    use sha2::{Digest,Sha256};
    let key=serde_json::to_vec(&(item.provider.id(),match item.category {
        CatalogCategory::Albums=>"album", CatalogCategory::Playlists=>"playlist", CatalogCategory::Songs=>"song"
    },&item.id)).expect("fixed catalog identity");
    let hash=Sha256::digest(key).iter().map(|b|format!("{b:02x}")).collect::<String>();
    format!("online-detail/{hash}")
}
fn search_scroll_key(category:SearchCategory)->&'static str{
    match category{
        SearchCategory::Songs=>"online-search/songs",
        SearchCategory::Albums=>"online-search/albums",
        SearchCategory::Playlists=>"online-search/playlists",
    }
}

struct DetailEntry {
    id: u64,
    item: CatalogItem,
    result: Option<Result<CatalogDetail, CatalogError>>,
    scroll: UniformListScrollHandle,
    pending_scroll_restore:Option<f32>,
    filter_query:String,
    sort:DetailSort,
    projection_ready:bool,
    filter_index:Option<RouteFilterIndex>,
    filtered:Vec<CatalogItem>,
    suggestions:Vec<String>,
}
impl DetailEntry{
    fn clear_filter_data(&mut self){
        self.filter_query.clear();
        self.projection_ready=false;
        self.filter_index=None;
        self.filtered=Vec::new();
        self.suggestions=Vec::new();
    }
    fn visible_rows(&self)->&[CatalogItem]{
        if self.filter_query.is_empty()&&self.sort.0.is_none(){
            self.result.as_ref().and_then(|r|r.as_ref().ok()).map(|d|d.tracks.as_slice()).unwrap_or(&[])
        }else{&self.filtered}
    }
    fn refresh_filter(&mut self,query:&str,force:bool)->bool{
        if !force&&self.projection_ready&&self.filter_query==query{return false;}
        self.filter_query=query.to_owned();
        self.projection_ready=true;
        self.filtered=Vec::new();
        self.suggestions=Vec::new();
        if query.is_empty(){
            self.filter_index=None;
            if self.sort.0.is_none(){return true;}
        }
        let Some(Ok(detail))=self.result.as_ref() else{self.filter_index=None;return true;};
        let ordered=(0..detail.tracks.len()).collect::<Vec<_>>();
        let (mut selected,suggestions)=if query.is_empty(){(ordered,Vec::new())}else{
            let index=self.filter_index.get_or_insert_with(||online_detail_filter_index(&detail.tracks));
            index.select(&ordered,|i|Some(*i as i64),query)
        };
        self.sort.order(&mut selected,&detail.tracks);
        self.filtered=selected.into_iter().map(|i|detail.tracks[i].clone()).collect();
        self.suggestions=suggestions;
        true
    }
}
fn online_detail_filter_index(rows:&[CatalogItem])->RouteFilterIndex{
    RouteFilterIndex::new(rows.iter().enumerate().map(|(i,row)|
        (i as i64,FilterText::new(row.title.clone(),[row.artist.clone(),row.album.clone()]))))
}
fn online_detail_kind(category:CatalogCategory)->Option<OnlineCollectionKind>{
    match category{
        CatalogCategory::Albums=>Some(OnlineCollectionKind::Album),
        CatalogCategory::Playlists=>Some(OnlineCollectionKind::Playlist),
        CatalogCategory::Songs=>None,
    }
}
fn catalog_selection_key(item: &CatalogItem) -> String {
    format!("{}:{}", item.provider.id(), item.id)
}

pub struct OnlineCatalog {
    saved_catalog: Entity<SavedCatalog>,
    toolbar: Entity<ListenFreeOnlineSearchToolbars>,
    footer: Entity<ListenFreeOnlineSearchFooter>,
    grid: Entity<ListenFreeCollectionResults>,
    discover: Entity<ListenFreeDiscover>,
    covers: CoverMap,
    state: OnlineSearchToolbarState,
    query: String,
    rows: Vec<CatalogItem>,
    error: Option<String>,
    generation: u64,
    pending: Option<tokio::task::AbortHandle>,
    history: Vec<String>,
    history_writer: tokio::sync::mpsc::Sender<HistoryCommand>,
    width: f32,
    song_scroll: ScrollHandle,
    song_menu: Entity<ListenFreeSongContextMenu>,
    batch_menu: Entity<BatchMenuOverlay>,
    selection: Entity<TrackSelectionState<String>>,
    song_menu_focus: FocusHandle,
    menu_generation: u64,
    discover_menu_context: Option<(u64, DiscoverTrackContext)>,
    home: Option<CatalogHome>,
    home_busy: bool,
    home_partial_error: bool,
    home_attempted: Option<Instant>,
    home_generation: u64,
    home_serial: u64,
    home_request: Option<(u64, tokio::task::AbortHandle)>,
    details: BTreeMap<u64, DetailEntry>,
    detail_serial: u64,
    detail_request: Option<(u64, u64, tokio::task::AbortHandle)>,
    last_navigation_route:Option<ViewSwitchMessage>,
    request_serial: u64,
    height: f32,
    initial_scroll:std::collections::HashMap<String,f32>,
    remember_scroll:bool,
}
impl OnlineCatalog {
    fn new(cx: &mut Context<Self>) -> Self {
        let likes=crate::ui::library::mixed_catalog::likes_host(cx);
        cx.observe(&likes,|this,_,cx|this.sync(cx)).detach();

        let state = OnlineSearchToolbarState::default();
        let song_menu_focus = cx.focus_handle();
        let selection = cx.new(|_| TrackSelectionState::new());
        cx.observe(&selection, |_, _, cx| cx.notify()).detach();
        let batch_menu = BatchMenuOverlay::new(cx, Some(song_menu_focus.clone()));
        let song_menu = cx
            .new(|cx| ListenFreeSongContextMenu::new(Arc::new(SongContextSnapshot::default()), cx));
        let catalog_weak = cx.entity().downgrade();
        song_menu.update(cx, |m, _| {
            m.set_return_focus_handle(Some(song_menu_focus.clone()));
            m.set_on_event(Rc::new(move |event, _, cx| {
                if let SongContextEvent::CommandRequested {command, context, ..} = event {
                    let _ = catalog_weak.update(cx, |catalog, cx| {
                        if cx.global::<Models>().switcher_model.read(cx).current()
                            == ViewSwitchMessage::OnlineDiscover
                        {
                            if context.generation != catalog.menu_generation { return; }
                            if let Some((generation, source)) = &catalog.discover_menu_context {
                                catalog.discover_command(*generation, source, context.row_index,
                                    context.provider.as_str(), context.track_id.as_str(), command, false, cx);
                            }
                        } else {
                            catalog.catalog_command(context.generation, context.row_index,
                                context.provider.as_str(), context.track_id.as_str(), command, false, cx);
                        }
                    });
                }
            }));
        });
        let toolbar = cx.new(|cx| ListenFreeOnlineSearchToolbars::new(state.clone(), cx));
        let footer = cx.new(|cx| ListenFreeOnlineSearchFooter::new(state.clone(), cx));
        let grid = cx.new(|cx| {
            ListenFreeCollectionResults::new(Arc::new(CollectionResultsSnapshot::default()), cx)
        });
        let covers: CoverMap = Rc::new(RefCell::new(BTreeMap::new()));
        let cover_map = covers.clone();
        grid.update(cx, |v, cx| {
            v.set_artwork_renderer(
                Some(Rc::new(move |request, _, _| {
                    let map = cover_map.borrow();
                    let url = map.get(request.resource_key)?;
                    Some(render_catalog_cover(
                        request.element_key,
                        url,
                        request.visual_size,
                        request.corner_radius,
                        request.source_pixel_size,
                    ))
                })),
                cx,
            )
        });
        let weak = cx.weak_entity();
        let handler: super::listenfree_online_toolbar::OnlineSearchToolbarEventHandler =
            Rc::new(move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| this.event(event, cx));
            });
        toolbar.update(cx, |v, _| v.set_on_event(handler.clone()));
        footer.update(cx, |v, _| v.set_on_event(handler));
        let footer_clone = footer.clone();
        grid.update(cx, |v, cx| {
            v.set_footer_renderer(
                Some(Rc::new(move |_, _, _| {
                    footer_clone.clone().into_any_element()
                })),
                FOOTER_TOTAL_HEIGHT,
                cx,
            );
        });
        let weak = cx.weak_entity();
        grid.update(cx, |v, _| {
            v.set_on_event(Rc::new(move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    let CollectionResultsEvent::CollectionActivated {
                        item_id,
                        dataset_generation,
                    } = event;
                    if this.generation != dataset_generation
                        || cx.global::<Models>().switcher_model.read(cx).current()
                            != ViewSwitchMessage::OnlineSearch
                    {
                        return;
                    }
                    let category = match item_id.kind {
                        CollectionKind::Album => CatalogCategory::Albums,
                        CollectionKind::Playlist => CatalogCategory::Playlists,
                    };
                    if let Some(item) = this
                        .rows
                        .iter()
                        .find(|r| {
                            r.provider.id() == item_id.provider.as_str()
                                && r.category == category
                                && r.id == item_id.id
                        })
                        .cloned()
                    {
                        // Avoid updating the grid from its own event callback.
                        let weak = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| this.open_detail(item, cx));
                        });
                    }
                });
            }))
        });
        let discover =
            cx.new(|cx| ListenFreeDiscover::new(Arc::new(DiscoverSnapshot::default()), cx));
        let cover_map = covers.clone();
        discover.update(cx, |v, cx| {
            v.set_artwork_renderer(
                Some(Rc::new(move |request, _, _| {
                    let map = cover_map.borrow();
                    let url = map.get(request.resource_key)?;
                    Some(render_catalog_cover(
                        request.element_key,
                        url,
                        request.visual_size,
                        request.corner_radius,
                        request.source_pixel_size,
                    ))
                })),
                cx,
            )
        });
        let weak = cx.weak_entity();
        discover.update(cx, |v, _| {
            v.set_on_event(Rc::new(move |event, window, cx| {
                let context_pos = window.mouse_position();
                // The child is still in its click callback: defer so syncing its
                // snapshot never tries to update an already borrowed entity.
                let weak = weak.clone();
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if cx.global::<Models>().switcher_model.read(cx).current()
                            != ViewSwitchMessage::OnlineDiscover
                        {
                            return;
                        }
                        match event {
                            DiscoverEvent::HistoryRequested {
                                term, generation, ..
                            } if generation == this.home_generation
                                && this.history.contains(&term) =>
                            {
                                this.submit(&term, cx);
                                let nav = cx.global::<Models>().switcher_model.clone();
                                nav.update(cx, |_, cx| cx.emit(ViewSwitchMessage::OnlineSearch));
                            }
                            DiscoverEvent::ClearHistory { generation }
                                if generation == this.home_generation =>
                            {
                                this.history_command(HistoryCommand::Clear,cx);
                            }
                            DiscoverEvent::Refresh { generation }
                                if generation == this.home_generation =>
                            {
                                this.refresh_home(cx)
                            }
                            DiscoverEvent::TrackCommand {
                                command: DiscoverTrackCommand::OpenContextMenu { .. },
                                track_id,
                                row_index,
                                context,
                                generation,
                            } if generation == this.home_generation => {
                                let exact = track_id.sub_id.is_none() && this.discover_rows(&context)
                                    .get(row_index).is_some_and(|r| {
                                        r.category == CatalogCategory::Songs
                                            && r.id == track_id.id
                                            && track_id.provider.as_str() == r.provider.id()
                                    });
                                if exact {
                                    this.invalidate_song_menu(cx);
                                    this.discover_menu_context = Some((generation, context));
                                    let generation = this.menu_generation;
                                    let locale = if language(cx) {
                                        SongContextLocale::Chinese
                                    } else {
                                        SongContextLocale::English
                                    };
                                    let dark = this.state.dark_mode;
                                    let target = SongContextTarget::new(
                                        SongProviderId::new(track_id.provider.as_str()),
                                        TrackStableId::new(track_id.id),
                                        row_index,
                                        generation,
                                        SongTrackFlags::online(),
                                    );
                                    this.song_menu.update(cx, |m, cx| {
                                        m.sync_snapshot(
                                            Arc::new(SongContextSnapshot {
                                                generation,
                                                locale,
                                                theme: SongContextTheme { dark_mode: dark },
                                                capabilities: catalog_menu_capabilities(locale, CatalogProvider::Netease, true, cx),
                                                motion: MenuMotionConfig {
                                                    motion_enabled: !crate::ui::util::reduced_motion_enabled(cx),
                                                    reduced_motion: crate::ui::util::reduced_motion_enabled(cx),
                                                    bright_style: crate::ui::util::bright_motion_style(cx),
                                                },
                                                ..Default::default()
                                            }),
                                            cx,
                                        );
                                        if m.open_at(
                                            context_pos.x.into(),
                                            context_pos.y.into(),
                                            target,
                                            cx,
                                        ).is_ok() {
                                            m.focus_handle().focus(window, cx);
                                        }
                                    });
                                }
                            }
                            DiscoverEvent::TrackActivated { track_id, row_index, context, generation }
                                if track_id.sub_id.is_none() => {
                                this.discover_command(generation, &context, row_index,
                                    track_id.provider.as_str(), &track_id.id, SongContextCommand::PlayNow, true, cx);
                            }
                            DiscoverEvent::TrackCommand { command, track_id, row_index, context, generation }
                                if track_id.sub_id.is_none() => {
                                let command = match command {
                                    DiscoverTrackCommand::PlayNow => SongContextCommand::PlayNow,
                                    DiscoverTrackCommand::PlayNext => SongContextCommand::PlayNext,
                                    DiscoverTrackCommand::Favorite => SongContextCommand::Favorite,
                                    DiscoverTrackCommand::Download => SongContextCommand::Download,
                                    _ => return,
                                };
                                this.discover_command(generation, &context, row_index,
                                    track_id.provider.as_str(), &track_id.id, command, false, cx);
                            }
                            DiscoverEvent::CollectionActivated {
                                item_id,
                                origin,
                                generation,
                                ..
                            } if generation == this.home_generation => {
                                if let Some(item) = this.home_item(&item_id, origin) {
                                    this.open_detail(item, cx);
                                }
                            }
                            _ => {}
                        }
                    });
                });
            }));
        });
        let nav = cx.global::<Models>().switcher_model.clone();
        cx.observe(&nav, |this, _, cx| this.on_route(cx)).detach();
        let settings = cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&settings, |this, _, cx| this.sync(cx)).detach();
        cx.observe_global::<Theme>(|this, cx| this.sync(cx))
            .detach();
        meliora_ui_core::canvas_background::observe_palette(cx,|this,cx| {
            if (is_scope(cx)||matches!(cx.global::<Models>().switcher_model.read(cx).current(),ViewSwitchMessage::OnlineCollection(..))) && this.state.canvas_dark != meliora_ui_core::canvas_background::is_dark_canvas(cx) {
                this.sync(cx);
            }
        }).detach();
        let saved_catalog = saved_catalog::host(cx);
        cx.observe(&saved_catalog, |_,_,cx| cx.notify()).detach();
        let pool=cx.global::<meliora_library::Pool>().0.clone();
        let (history_writer,mut history_updates)=search_history::start(pool);
        cx.spawn(async move|this,cx|{
            while history_updates.changed().await.is_ok(){
                let update=history_updates.borrow_and_update().clone();
                if this.update(cx,|this,cx|match update{
                    HistoryUpdate::Rows(rows)=>{
                        if rows!=this.history {
                            this.history=rows;
                            // Don't invalidate a search result's open song menu
                            // merely because its private history committed.
                            if cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::OnlineDiscover {
                                this.sync(cx);
                            }
                        }
                    }
                    HistoryUpdate::Failed=>this.history_failed(cx),
                    HistoryUpdate::Pending=>{},
                }).is_err(){break;}
            }
        }).detach();
        let remember_scroll=cx.global::<SettingsGlobal>().model.read(cx).interface.remember_scroll_position;
        let initial_scroll=if remember_scroll {cx.global::<Models>().library_scroll_offsets.iter()
            .filter(|(key,value)|crate::ui::library::valid_online_scroll_key(key)&&value.is_finite())
            .map(|(k,v)|(k.clone(),*v)).collect()} else {Default::default()};
        Self {
            saved_catalog,
            toolbar,
            footer,
            grid,
            discover,
            covers,
            state,
            query: String::new(),
            rows: Vec::new(),
            error: None,
            generation: 0,
            pending: None,
            history: Vec::new(),
            history_writer,
            width: 700.,
            song_scroll: ScrollHandle::new(),
            song_menu,
            batch_menu,
            selection,
            song_menu_focus,
            menu_generation: 1,
            discover_menu_context: None,
            home: None,
            home_busy: false,
            home_partial_error: false,
            home_attempted: None,
            home_generation: 0,
            home_serial: 0,
            home_request: None,
            details: BTreeMap::new(),
            detail_serial: 0,
            detail_request: None,
            last_navigation_route:None,
            request_serial: 0,
            height: 600.,
            initial_scroll,
            remember_scroll,
        }
    }
    pub(crate) fn persisted_scroll(&self,cx:&App)->Option<(String,f32)> {
        if !self.remember_scroll {return None;}
        let route=cx.global::<Models>().switcher_model.read(cx).current();
        match route{
            ViewSwitchMessage::OnlineDiscover if self.home.is_some()=>Some(("online-discover".into(),
                self.discover.read(cx).persisted_scroll())),
            ViewSwitchMessage::OnlineSearch if !self.state.busy && !self.rows.is_empty()=>{
                let y=if self.state.category==SearchCategory::Songs {
                    f32::from(-self.song_scroll.offset().y)
                }else{self.grid.read(cx).save_scroll_state().scroll_y};
                Some((search_scroll_key(self.state.category).into(),y.max(0.)))
            },
            ViewSwitchMessage::OnlineCollection(id,_)=>{
                let entry=self.details.get(&id)?;
                if entry.result.as_ref()?.as_ref().ok()?.tracks.is_empty(){return None;}
                let y=entry.pending_scroll_restore.unwrap_or_else(||f32::from(-entry.scroll.0.borrow().base_handle.offset().y));
                Some((collection_scroll_key(&entry.item),y.max(0.)))
            },
            _=>None,
        }
    }
    fn on_route(&mut self, cx: &mut Context<Self>) {
        let route = cx.global::<Models>().switcher_model.read(cx).current();
        let previous=self.last_navigation_route.replace(route);
        let changed=previous!=Some(route);
        if !changed {
            if let ViewSwitchMessage::OnlineCollection(id,_)=route{
                self.request_detail(id,cx);
                self.refresh_detail_filter(id,false,cx);
            }
            return;
        }
        if let Some(ViewSwitchMessage::OnlineCollection(id,_))=previous{
            // Route query and scroll remain in navigation/entry; release
            // transient normalized metadata and duplicate filtered rows while hidden.
            if let Some(entry)=self.details.get_mut(&id){entry.clear_filter_data();}
        }
        self.invalidate_song_menu(cx);
        self.selection.update(cx, |sel, cx| {
            if sel.clear() {
                cx.notify();
            }
        });
        if let Some((id, _, task)) = self.detail_request.as_ref() {
            if !matches!(route,ViewSwitchMessage::OnlineCollection(route_id,_) if route_id==*id) {
                task.abort();
                self.detail_request = None;
            }
        }
        if let ViewSwitchMessage::OnlineCollection(id,_) = route {
            self.request_detail(id, cx);
            self.refresh_detail_filter(id,false,cx);
            if let Some(entry) = self.details.get(&id) {
                let artwork = entry
                    .item
                    .artwork
                    .as_deref()
                    .and_then(catalog_search::catalog_cover_url)
                    .map(|url| {
                        crate::ui::components::managed_image::ManagedImageKey::CatalogCover(
                            url.to_string().into(),
                        )
                    });
                let route_artwork = cx.global::<Models>().route_artwork.clone();
                if *route_artwork.read(cx) != artwork {
                    route_artwork.write(cx, artwork);
                }
            }
        }
        if route == ViewSwitchMessage::OnlineDiscover
            && self
                .home_attempted
                .is_none_or(|t| t.elapsed().as_secs() >= 1800)
        {
            self.refresh_home(cx);
        }
        self.sync(cx);
    }
    fn refresh_home(&mut self, cx: &mut Context<Self>) {
        if self.home_busy {
            return;
        }
        self.home_busy = true;
        self.home_partial_error = false;
        self.home_attempted = Some(Instant::now());
        self.sync(cx);
        let worker = meliora_core::RUNTIME.spawn(catalog_search::discover_home());
        self.home_serial = self.home_serial.wrapping_add(1);
        let serial = self.home_serial;
        self.home_request = Some((serial, worker.abort_handle()));
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |this, cx| {
                if !this.home_request.as_ref().is_some_and(|(current, _)| *current == serial) { return; }
                this.home_request = None;
                this.home_busy = false;
                this.home_partial_error = result.as_ref().map_or(true, |home| {
                    home.recommendations.is_err()
                        || home.charts.is_err()
                        || home.daily.is_err()
                        || home.previews.iter().any(Result::is_err)
                });
                if let Ok(mut home) = result {
                    // Keep successful sections when another update has failed,
                    // exactly as the original page does. Busy/error never
                    // imply unavailable data is playable.
                    if let Some(old) = this.home.take() {
                        if home.recommendations.is_err() && old.recommendations.is_ok() {
                            home.recommendations = old.recommendations;
                        }
                        if home.charts.is_err() && old.charts.is_ok() {
                            home.charts = old.charts;
                        }
                        if home.daily.is_err() && !matches!(&home.daily, Err(CatalogError::Account)) && old.daily.is_ok() {
                            home.daily = old.daily;
                        }
                        for (slot, previous) in home.previews.iter_mut().zip(old.previews) {
                            if slot.is_err() && previous.is_ok() {
                                *slot = previous;
                            }
                        }
                    }
                    this.home = Some(home);
                    this.home_generation = this.home_generation.wrapping_add(1);
                }
                this.sync(cx);
            });
        })
        .detach();
    }
    fn home_item(
        &self,
        id: &DiscoverCollectionId,
        origin: DiscoverCollectionOrigin,
    ) -> Option<CatalogItem> {
        if id.provider.as_str() != "wy" {
            return None;
        }
        let home = self.home.as_ref()?;
        let rows = match origin {
            DiscoverCollectionOrigin::Recommendation
                if id.kind == DiscoverCollectionKind::Playlist =>
            {
                home.recommendations.as_ref().ok()?
            }
            DiscoverCollectionOrigin::AllCharts if id.kind == DiscoverCollectionKind::Chart => {
                home.charts.as_ref().ok()?
            }
            _ => return None,
        };
        rows.iter()
            .find(|v| v.item.id == id.id)
            .map(|v| v.item.clone())
    }
    fn open_detail(&mut self, item: CatalogItem, cx: &mut Context<Self>) {
        if item.provider==CatalogProvider::Bilibili && !self.state.bilibili_enabled {return;}
        let Some(kind)=online_detail_kind(item.category) else{return;};
        let existing = self.details.iter().find_map(|(&id, entry)| {
            (entry.item.provider == item.provider
                && entry.item.category == item.category
                && entry.item.id == item.id)
                .then_some(id)
        });
        let id = if let Some(id) = existing {
            if let Some(entry) = self.details.get_mut(&id) {
                let incomplete = match entry.result.as_ref() {
                    Some(Err(_)) => true,
                    Some(Ok(result)) => {
                        result.total.is_some_and(|n| n > result.tracks.len() as u64)
                    }
                    None => false,
                };
                if incomplete {
                    entry.result = None;
                    entry.clear_filter_data();
                }
            }
            id
        } else {
            self.detail_serial += 1;
            let id = self.detail_serial;
            let pending_scroll_restore=self.initial_scroll.remove(&collection_scroll_key(&item));
            self.details.insert(
                id,
                DetailEntry {
                    id,
                    item,
                    result: None,
                    scroll: UniformListScrollHandle::new(),
                    pending_scroll_restore,
                    filter_query:String::new(),sort:DetailSort::default(),projection_ready:false,filter_index:None,filtered:Vec::new(),suggestions:Vec::new(),
                },
            );
            // Navigation history is bounded; keep only that many identities.
            while self.details.len() > 100 {
                self.details.pop_first();
            }
            id
        };
        let cover_key = self
            .details
            .get(&id)
            .and_then(|e| e.item.artwork.as_deref())
            .and_then(catalog_search::catalog_cover_url)
            .map(|url| {
                crate::ui::components::managed_image::ManagedImageKey::CatalogCover(
                    url.to_string().into(),
                )
            });
        crate::ui::library::collection_morph::arm_grid_cover_morph_from_remembered(cover_key, cx);
        let nav = cx.global::<Models>().switcher_model.clone();
        nav.update(cx, |_, cx| cx.emit(ViewSwitchMessage::OnlineCollection(id,kind)));
        if self.last_navigation_route==Some(ViewSwitchMessage::OnlineCollection(id,kind)){
            self.request_detail(id,cx);
            self.refresh_detail_filter(id,true,cx);
        }
    }
    fn refresh_detail_filter(&mut self,id:u64,force:bool,cx:&mut Context<Self>){
        let nav=cx.global::<Models>().switcher_model.clone();
        let scope=nav.read(cx).current();
        if !matches!(scope,ViewSwitchMessage::OnlineCollection(route_id,_) if route_id==id){return;}
        let query=nav.read(cx).route_filter(scope).to_owned();
        let Some(entry)=self.details.get_mut(&id) else{return;};
        let title=entry.result.as_ref().and_then(|r|r.as_ref().ok()).map(|r|r.collection.title.clone()).unwrap_or_else(||entry.item.title.clone());
        let changed=entry.refresh_filter(&query,force);
        if changed{
            let base=&entry.scroll.0.borrow().base_handle;
            let row_height=crate::ui::library_table::listenfree_song_layout::compute_song_metrics(
                crate::ui::library_table::listenfree_song_layout::is_compact_width((self.width-48.).max(0.))).row_height;
            let max=(row_height*entry.visible_rows().len() as f32
                +meliora_ui_core::navigation::FLOATING_ISLAND_SCROLL_CLEARANCE
                -f32::from(base.bounds().size.height)).max(0.);
            // Only consume a persisted anchor once actual rows exist. The
            // measured uniform list then clamps it to the full new viewport.
            if !entry.visible_rows().is_empty() && query.is_empty() && let Some(y)=entry.pending_scroll_restore.take(){
                base.set_offset(gpui::point(px(0.),px(-y.max(0.))));
            }else{
                if !query.is_empty(){entry.pending_scroll_restore=None;}
                let y=f32::from(base.offset().y);
                base.set_offset(gpui::point(px(0.),px(y.clamp(-max,0.))));
            }
        }
        let suggestions=entry.suggestions.clone();
        let ordered_keys = changed.then(|| {
            entry
                .visible_rows()
                .iter()
                .map(catalog_selection_key)
                .collect::<Vec<_>>()
        });
        if nav.read(cx).route_title(scope)!=Some(title.as_str()) || nav.read(cx).route_suggestions(scope)!=suggestions.as_slice(){
            cx.defer(move|cx|nav.update(cx,|nav,cx|{
                let title=nav.set_route_title(scope,title);
                let rows=nav.set_route_suggestions(scope,&query,suggestions);
                if title||rows{cx.notify();}
            }));
        }
        if let Some(ordered) = ordered_keys {
            self.selection.update(cx, |sel, cx| {
                if sel.retain_visible(&ordered) {
                    cx.notify();
                }
            });
        }
        if changed{self.invalidate_song_menu(cx);cx.notify();}
    }
    fn sort_detail(&mut self,id:u64,column:DetailSortColumn,cx:&mut Context<Self>){
        if !matches!(cx.global::<Models>().switcher_model.read(cx).current(),ViewSwitchMessage::OnlineCollection(current,_) if current==id){return;}
        let Some(entry)=self.details.get_mut(&id) else{return;};
        entry.sort.cycle(column);
        self.refresh_detail_filter(id,true,cx);
    }
    fn request_detail(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.detail_request.is_some() {
            return;
        }
        let Some(entry) = self.details.get(&id) else {
            return;
        };
        if entry.result.is_some() || (entry.item.provider==CatalogProvider::Bilibili && !self.state.bilibili_enabled) {
            return;
        }
        let item = entry.item.clone();
        let worker = meliora_core::RUNTIME
            .spawn(async move { catalog_search::collection_detail(&item).await });
        self.request_serial = self.request_serial.wrapping_add(1);
        let request_id = self.request_serial;
        self.detail_request = Some((id, request_id, worker.abort_handle()));
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |this, cx| {
                if !this
                    .detail_request
                    .as_ref()
                    .is_some_and(|(current, serial, _)| *current == id && *serial == request_id)
                {
                    return;
                }
                this.detail_request = None;
                if let Some(entry) = this.details.get_mut(&id) {
                    entry.result = Some(result.unwrap_or(Err(CatalogError::Network)));
                    entry.clear_filter_data();
                }
                // Keep at most four loaded collection datasets (up to 5,000
                // rows each); old history retains only id/scroll and reloads.
                let mut loaded = this.details.values().filter(|e| e.result.is_some()).count();
                for (&other, entry) in &mut this.details {
                    if loaded <= 4 {
                        break;
                    }
                    if other != id && entry.result.take().is_some() {
                        entry.clear_filter_data();
                        loaded -= 1;
                    }
                }
                this.refresh_detail_filter(id,true,cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn event(&mut self, event: OnlineSearchToolbarEvent, cx: &mut Context<Self>) {
        match event {
            OnlineSearchToolbarEvent::PlatformSelected(p) => {
                if p==SearchPlatform::Bili && !self.state.bilibili_enabled {return;}
                if self.state.platform == p {
                    return;
                }
                self.state.platform = p;
                if p==SearchPlatform::Bili && self.state.category==SearchCategory::Albums {
                    self.state.category=SearchCategory::Songs;
                }
                self.state.current_page = 1;
            }
            OnlineSearchToolbarEvent::CategorySelected(c) => {
                if (c==SearchCategory::Albums && self.state.bilibili_selected()) || self.state.category == c {
                    return;
                }
                self.state.category = c;
                self.state.current_page = 1;
            }
            OnlineSearchToolbarEvent::PageRequested(p) => {
                if p == self.state.current_page || p > self.state.page_count || p == 0 {
                    return;
                }
                self.state.current_page = p;
            }
        }
        self.request(cx);
    }
    fn history_failed(&self,cx:&App){
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
            localized(language(cx),"搜索历史无法保存或读取，请重试。","Could not read or save search history. Please retry.").into()));
    }
    fn history_command(&self,command:HistoryCommand,cx:&App){
        if self.history_writer.try_send(command).is_err(){self.history_failed(cx);}
    }
    fn submit(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.chars().take(201).collect();
        if let Some(command)=HistoryCommand::record(query){
            self.history_command(command,cx);
        }
        // Original PortableSession selects the provider on a pasted service
        // link. Only an exact public host may affect the selection.
        if let Some(platform)=search_provider_hint(query){self.state.platform=platform;}
        self.state.current_page = 1;
        self.request(cx);
    }
    fn request(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.pending.take() {
            p.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        self.selection.update(cx, |sel, cx| {
            if sel.clear() {
                cx.notify();
            }
        });
        self.error = None;
        self.state.busy = false;
        self.state.has_query = !self.query.is_empty();
        self.state.total_results = None;
        self.state.result_len = 0;
        self.state.page_count = self.state.current_page.max(1);
        self.song_scroll.set_offset(point(px(0.), px(0.)));
        if self.query.is_empty() {
            self.sync(cx);
            return;
        }
        let provider = match self.state.platform {
            SearchPlatform::Kw => CatalogProvider::Kuwo,
            SearchPlatform::Kg=>CatalogProvider::Kugou,
            SearchPlatform::Mg=>CatalogProvider::Migu,
            SearchPlatform::Tx => CatalogProvider::Tencent,
            SearchPlatform::Wy => CatalogProvider::Netease,
            SearchPlatform::Bili if self.state.bilibili_enabled => CatalogProvider::Bilibili,
            _ => {
                self.error = Some(
                    localized(
                        language(cx),
                        "该平台元数据接口尚未接入",
                        "This catalog provider is not yet connected",
                    )
                    .into(),
                );
                self.sync(cx);
                return;
            }
        };
        let category = match self.state.category {
            SearchCategory::Songs => CatalogCategory::Songs,
            SearchCategory::Playlists => CatalogCategory::Playlists,
            SearchCategory::Albums => CatalogCategory::Albums,
        };
        self.state.busy = true;
        self.sync(cx);
        let (query, page, generation) =
            (self.query.clone(), self.state.current_page, self.generation);
        let worker = meliora_core::RUNTIME
            .spawn(async move { catalog_search::search(provider, category, &query, page).await });
        self.pending = Some(worker.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.pending = None;
                this.state.busy = false;
                match result {
                    Ok(Ok(p)) => {
                        this.state.result_len = p.rows.len();
                        this.state.total_results = p.total;
                        if p.partial {
                            let (zh_msg, en_msg) = if provider == CatalogProvider::Bilibili {
                                (
                                    "部分视频详情加载失败，结果不完整。",
                                    "Some video details could not be loaded.",
                                )
                            } else {
                                (
                                    "部分搜索结果加载不完整。",
                                    "Some search results could not be loaded.",
                                )
                            };
                            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
                                localized(language(cx), zh_msg, en_msg).into(),
                            ));
                        }
                        this.state.page_count = p.page_count.or_else(||p
                            .total
                            .map(|n| n.div_ceil(u64::from(PAGE_SIZE)).clamp(1, 10_000) as u32))
                            .unwrap_or_else(|| {
                                if p.rows.len() >= PAGE_SIZE as usize {
                                    page.saturating_add(1)
                                } else {
                                    page
                                }
                            });
                        this.state.page_count = this.state.page_count.max(page);
                        this.rows = p.rows;
                    }
                    other => {
                        let zh = language(cx);
                        this.error = Some(
                            match other {
                                Ok(Err(CatalogError::UnsupportedResponse)) => localized(
                                    zh,
                                    "该来源返回的目录格式暂不支持",
                                    "Unsupported catalog response",
                                ),
                                Ok(Err(CatalogError::OverseasCatalog)) => localized(
                                    zh,
                                    "网易云返回海外地区的不可解析目录格式，未绕过该限制。可稍后在正常授权网络环境重试。",
                                    "NetEase returned an opaque overseas catalog response. This limit was not bypassed; retry later on your usual authorized network.",
                                ),
                                Ok(Err(CatalogError::Account)) => localized(zh,"当前来源账号凭据无效、已撤销或不可读取，请在设置中检查。","Provider credential invalid or revoked. Check Accounts in Settings."),
                                Ok(Err(CatalogError::Service)) => localized(
                                    zh,
                                    "目录服务拒绝请求",
                                    "Catalog service refused request",
                                ),
                                Ok(Err(CatalogError::InvalidQuery)) => {
                                    localized(zh, "搜索词过长或含无效字符", "Invalid search term")
                                }
                                Ok(Err(CatalogError::Limit)) => localized(
                                    zh,
                                    "目录响应超过限制",
                                    "Catalog response exceeded limit",
                                ),
                                _ => localized(
                                    zh,
                                    "搜索失败，请检查网络或稍后重试",
                                    "Search failed; check the network",
                                ),
                            }
                            .to_owned(),
                        );
                    }
                }
                this.sync(cx);
            });
        })
        .detach();
    }
    fn invalidate_song_menu(&mut self, cx: &mut Context<Self>) {
        self.menu_generation = self.menu_generation.wrapping_add(1);
        self.discover_menu_context = None;
        let generation = self.menu_generation;
        self.batch_menu.update(cx, |m, cx| m.close(cx));
        self.song_menu.update(cx, |m, cx| {
            m.sync_snapshot(
                Arc::new(SongContextSnapshot {
                    generation,
                    ..Default::default()
                }),
                cx,
            );
        });
    }
    fn invalidate_provider_metadata(&mut self, provider: CatalogProvider, cx: &mut Context<Self>) {
        if provider == CatalogProvider::Netease {
            // Recommendations/charts/preview tiles are public, but daily rows
            // may be personalized. Immediately erase that section and cancel
            // the old refresh rather than letting it refill after logout.
            if let Some((_, task)) = self.home_request.take() { task.abort(); }
            self.home_busy = false;
            self.home_attempted = None;
            self.home_partial_error = true;
            self.home_generation = self.home_generation.wrapping_add(1);
            if let Some(home) = &mut self.home { home.daily = Err(CatalogError::Account); }
        }
        let selected = match self.state.platform {
            SearchPlatform::Kw => Some(CatalogProvider::Kuwo),
            SearchPlatform::Kg=>Some(CatalogProvider::Kugou),
            SearchPlatform::Mg=>Some(CatalogProvider::Migu),
            SearchPlatform::Tx => Some(CatalogProvider::Tencent),
            SearchPlatform::Wy => Some(CatalogProvider::Netease),
            SearchPlatform::Bili => Some(CatalogProvider::Bilibili),
        };
        if selected == Some(provider) {
            if let Some(task) = self.pending.take() { task.abort(); }
            self.generation = self.generation.wrapping_add(1);
            self.rows.clear(); self.error = None;
            self.state.busy = false; self.state.has_query = false;
            self.state.result_len = 0; self.state.total_results = None;
            self.state.current_page = 1; self.state.page_count = 1;
            self.song_scroll.set_offset(point(px(0.0), px(0.0)));
        }
        if self.detail_request.as_ref().is_some_and(|(id, _, _)| {
            self.details.get(id).is_some_and(|entry| entry.item.provider == provider)
        }) {
            if let Some((_, _, task)) = self.detail_request.take() { task.abort(); }
        }
        let nav = cx.global::<Models>().switcher_model.clone();
        if let ViewSwitchMessage::OnlineCollection(id,_) = nav.read(cx).current() {
            if self.details.get(&id).is_some_and(|entry| entry.item.provider == provider) {
                cx.defer(move |cx| nav.update(cx, |_, cx| cx.emit(ViewSwitchMessage::OnlineSearch)));
            }
        }
        self.details.retain(|_, entry| entry.item.provider != provider);
        self.selection.update(cx, |sel, cx| {
            if sel.clear() {
                cx.notify();
            }
        });
        self.sync(cx);
        cx.notify();
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        self.invalidate_song_menu(cx);
        let zh = language(cx);
        let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        let bg = cx.global::<Theme>().background_primary;
        let dark = bg.red * 0.2126 + bg.green * 0.7152 + bg.blue * 0.0722 < 0.5;
        self.state.locale = if zh {
            SearchLocale::Chinese
        } else {
            SearchLocale::English
        };
        self.state.name_style = if settings.source_original_names { PlatformNameStyle::Original } else { PlatformNameStyle::Alias };
        self.state.dark_mode = dark;
        self.state.canvas_dark = meliora_ui_core::canvas_background::is_dark_canvas(cx);
        self.state.reduced_motion = settings.reduced_motion;
        self.state.bright_motion_style = settings.motion_style.is_bright();
        let remember = settings.remember_scroll_position;
        if self.remember_scroll && !remember {
            self.initial_scroll.clear();
            self.song_scroll.set_offset(point(px(0.),px(0.)));
            for entry in self.details.values_mut(){
                entry.pending_scroll_restore=None;
                entry.scroll.0.borrow().base_handle.set_offset(point(px(0.),px(0.)));
            }
        }
        self.remember_scroll=remember;
        let bili_enabled=settings.bilibili_source_enabled;
        if !bili_enabled && self.state.bilibili_enabled {
            if self.state.platform==SearchPlatform::Bili {
                if let Some(task)=self.pending.take(){task.abort();}
                self.generation=self.generation.wrapping_add(1);
                self.state.platform=SearchPlatform::Kw;
                self.state.category=SearchCategory::Songs;
                self.state.current_page=1;
                self.state.page_count=1;
                self.state.busy=false;
                self.state.has_query=false;
                self.state.total_results=None;
                self.state.result_len=0;
                self.rows.clear();
                self.error=None;
            }
            if self.detail_request.as_ref().is_some_and(|(id,_,_)| self.details.get(id).is_some_and(|entry|entry.item.provider==CatalogProvider::Bilibili)){
                if let Some((_,_,task))=self.detail_request.take(){task.abort();}
            }
            let nav=cx.global::<Models>().switcher_model.clone();
            if let ViewSwitchMessage::OnlineCollection(id,_)=nav.read(cx).current() {
                if self.details.get(&id).is_some_and(|entry|entry.item.provider==CatalogProvider::Bilibili) {
                    cx.defer(move |cx|nav.update(cx,|_,cx|cx.emit(ViewSwitchMessage::OnlineSearch)));
                }
            }
            self.details.retain(|_,entry|entry.item.provider!=CatalogProvider::Bilibili);
        }
        self.state.bilibili_enabled=bili_enabled;
        // Replace the opaque capability map on every snapshot, not a
        // general URL passthrough. Existing managed image cache owns bytes.
        {
            let mut covers = self.covers.borrow_mut();
            covers.clear();
            let mut insert = |item: &CatalogItem| {
                if let (Some(key), Some(url)) = (art_key(item), item.artwork.as_ref()) {
                    covers.insert(key, url.clone());
                }
            };
            for r in &self.rows {
                insert(r);
            }
            if let Some(home) = self.home.as_ref() {
                for r in home
                    .recommendations
                    .as_ref()
                    .ok()
                    .into_iter()
                    .flatten()
                    .chain(home.charts.as_ref().ok().into_iter().flatten())
                {
                    insert(&r.item);
                }
                for preview in home.previews.iter().filter_map(|p| p.as_ref().ok()) {
                    for r in &preview.tracks {
                        insert(r);
                    }
                }
                if let Ok((r, _)) = &home.daily {
                    for item in r {
                        insert(item);
                    }
                }
            }
        }
        let category = match self.state.category {
            SearchCategory::Songs => CollectionCategory::Songs,
            SearchCategory::Playlists => CollectionCategory::Playlists,
            SearchCategory::Albums => CollectionCategory::Albums,
        };
        let provider = ProviderId::new(self.state.platform.id_str());
        let items: Vec<_> = self
            .rows
            .iter()
            .filter_map(|r| {
                let kind = match r.category {
                    CatalogCategory::Albums => CollectionKind::Album,
                    CatalogCategory::Playlists => CollectionKind::Playlist,
                    CatalogCategory::Songs => return None,
                };
                let subtitle = match r.count {
                    Some(n) => format!(
                        "{}{}{}{}",
                        r.artist,
                        if r.artist.is_empty() { "" } else { " · " },
                        n,
                        localized(zh, " 首", " tracks")
                    ),
                    None => r.artist.clone(),
                };
                Some(CollectionItem::new(
                    CollectionItemId::new(provider.clone(), kind, r.id.clone()),
                    r.title.clone(),
                    subtitle,
                    art_key(r).map(CollectionArtwork::new),
                ))
            })
            .collect();
        let snapshot = CollectionResultsSnapshot {
            dataset: CollectionDatasetId::new(
                CollectionDatasetKey::new(
                    self.query.clone(),
                    provider,
                    category,
                    self.state.current_page,
                ),
                self.generation,
            ),
            results: Arc::from(items),
            busy: self.state.busy,
            sanitized_error: self.error.clone(),
            locale: if zh {
                CollectionLocale::Chinese
            } else {
                CollectionLocale::English
            },
            theme: CollectionTheme {
                dark_mode: dark,
                canvas_dark: self.state.canvas_dark,
            },
            motion: CollectionMotion {
                motion_enabled: !self.state.reduced_motion,
                bright_style: self.state.bright_motion_style,
                reduced_motion: self.state.reduced_motion,
            },
            remember_scroll_position: remember,
            ..CollectionResultsSnapshot::default()
        };
        self.toolbar
            .update(cx, |v, cx| v.sync_state(self.state.clone(), cx));
        self.footer
            .update(cx, |v, cx| v.sync_state(self.state.clone(), cx));
        self.grid
            .update(cx, |v, cx| v.sync_snapshot(Arc::new(snapshot), cx));
        if remember && cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::OnlineSearch
            && !self.state.busy && !self.rows.is_empty() {
            if let Some(y)=self.initial_scroll.remove(search_scroll_key(self.state.category)){
                if self.state.category==SearchCategory::Songs {
                    self.song_scroll.set_offset(point(px(0.),px(-y.max(0.))));
                }else{
                    self.grid.update(cx,|view,cx|{
                        let mut saved=view.save_scroll_state(); saved.scroll_y=y.max(0.);
                        view.restore_scroll_state(&saved,cx);
                    });
                }
            }
        }
        let unavailable = || DiscoverSectionStatus::Unavailable {
            reason: Some(
                localized(
                    zh,
                    "暂时无法加载，请刷新重试",
                    "Unavailable; refresh to retry",
                )
                .into(),
            ),
        };
        let collection = |r: &HomeCollection, kind| {
            DiscoverCollectionItem::new(
                DiscoverCollectionId::new(DiscoverProviderId::new("wy"), kind, r.item.id.clone()),
                r.item.title.clone(),
                r.subtitle.clone(),
                r.play_count,
                art_key(&r.item).map(|k| DiscoverArtworkToken::new(k, 320)),
            )
        };
        let track = |r: &CatalogItem| {
            let mut item=DiscoverTrackItem::new(
                DiscoverTrackId::new(DiscoverProviderId::new("wy"), r.id.clone(), None),
                r.title.clone(),
                r.artist.clone(),
                r.album.clone(),
                r.duration_ms,
                art_key(r).map(|k| DiscoverArtworkToken::new(k, 256)),
            );
            item.liked=crate::ui::library::mixed_catalog::is_liked(r.provider.id(),&r.id,cx);
            item
        };
        let recommendations = self
            .home
            .as_ref()
            .and_then(|h| h.recommendations.as_ref().ok());
        let charts = self.home.as_ref().and_then(|h| h.charts.as_ref().ok());
        let daily = self.home.as_ref().and_then(|h| h.daily.as_ref().ok());
        let previews = self
            .home
            .as_ref()
            .map(|h| {
                h.previews
                    .iter()
                    .filter_map(|r| r.as_ref().ok())
                    .map(|d| DiscoverChartPreview {
                        chart_id: DiscoverCollectionId::new(
                            DiscoverProviderId::new("wy"),
                            DiscoverCollectionKind::Chart,
                            d.collection.id.clone(),
                        ),
                        title: d.collection.title.clone(),
                        tracks: Arc::from(d.tracks.iter().map(track).collect::<Vec<_>>()),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let discover = DiscoverSnapshot {
            generation: self.home_generation,
            locale: if zh {
                DiscoverLocale::Chinese
            } else {
                DiscoverLocale::English
            },
            theme: DiscoverTheme {
                dark_mode: dark,
                canvas_dark: self.state.canvas_dark,
            },
            motion: DiscoverMotion {
                motion_enabled: !self.state.reduced_motion,
                bright_style: self.state.bright_motion_style,
                reduced_motion: self.state.reduced_motion,
            },
            remember_scroll_position: remember,
            visible: cx.global::<Models>().switcher_model.read(cx).current()
                == ViewSwitchMessage::OnlineDiscover,
            home_busy: self.home_busy,
            home_error: self.home_partial_error.then(|| {
                localized(
                    zh,
                    "部分推荐暂时无法更新，请稍后重试",
                    "Some recommendations could not be updated; please try again",
                )
                .into()
            }),
            recommendations_status: if recommendations.is_some() {
                DiscoverSectionStatus::Available
            } else {
                unavailable()
            },
            recommendations: Arc::from(
                recommendations
                    .into_iter()
                    .flatten()
                    .map(|r| collection(r, DiscoverCollectionKind::Playlist))
                    .collect::<Vec<_>>(),
            ),
            charts_status: if charts.is_some() {
                DiscoverSectionStatus::Available
            } else {
                unavailable()
            },
            all_charts: Arc::from(
                charts
                    .into_iter()
                    .flatten()
                    .map(|r| collection(r, DiscoverCollectionKind::Chart))
                    .collect::<Vec<_>>(),
            ),
            chart_previews: Arc::from(previews),
            daily_status: if daily.is_some() {
                DiscoverSectionStatus::Available
            } else {
                unavailable()
            },
            daily_tracks: Arc::from(
                daily
                    .into_iter()
                    .flat_map(|(r, _)| r)
                    .map(track)
                    .collect::<Vec<_>>(),
            ),
            daily_source: if daily.is_some_and(|(_, fallback)| *fallback) {
                localized(zh, "网易云推荐新歌", "NetEase recommended new songs")
            } else {
                localized(zh, "网易云每日推荐", "NetEase daily recommendations")
            }
            .into(),
            search_history: Arc::from(self.history.clone()),
            capabilities: DiscoverCapabilities {
                allow_refresh: true,
                allow_collection_activate: true,
                allow_track_activate: meliora_core::online_sources::lx_resolver::probe_supports(CatalogProvider::Netease),
                allow_track_download: crate::ui::downloads::can_request(CatalogProvider::Netease,cx),
                allow_track_favorite: true,
                allow_track_play_next: meliora_core::online_sources::lx_resolver::probe_supports(CatalogProvider::Netease),
                allow_track_context_menu: true,
            },
            ..DiscoverSnapshot::default()
        };
        self.discover
            .update(cx, |v, cx| v.sync_snapshot(Arc::new(discover), cx));
        if remember && self.home.is_some() && !self.home_busy
            && cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::OnlineDiscover
            && let Some(y)=self.initial_scroll.remove("online-discover") {
            self.discover.update(cx,|view,cx|view.restore_persisted_y(y,cx));
        }
        cx.notify();
    }
    fn set_size(&mut self, w: f32, h: f32, cx: &mut Context<Self>) {
        if !w.is_finite()
            || !h.is_finite()
            || ((w - self.width).abs() < 0.5 && (h - self.height).abs() < 0.5)
        {
            return;
        }
        self.width = w;
        self.height = h;
        self.toolbar
            .update(cx, |v, cx| v.set_page_width(Some(w), cx));
        self.footer
            .update(cx, |v, cx| v.set_page_width(Some(w), cx));
        cx.notify();
    }
    fn visible_song_rows(&self, cx: &App) -> &[CatalogItem] {
        match cx.global::<Models>().switcher_model.read(cx).current() {
            ViewSwitchMessage::OnlineSearch => &self.rows,
            ViewSwitchMessage::OnlineCollection(id,_) => self.details.get(&id)
                .map(DetailEntry::visible_rows).unwrap_or(&[]),
            _ => &[],
        }
    }

    fn discover_rows(&self, context: &DiscoverTrackContext) -> &[CatalogItem] {
        discover_rows(self.home.as_ref(), context)
    }

    fn discover_command(&self, generation: u64, context: &DiscoverTrackContext, row_index: usize,
        provider: &str, id: &str, command: SongContextCommand, activate: bool, cx: &mut Context<Self>) {
        if generation != self.home_generation || provider != CatalogProvider::Netease.id()
            || cx.global::<Models>().switcher_model.read(cx).current() != ViewSwitchMessage::OnlineDiscover
        { return; }
        Self::play_catalog_row(self.discover_rows(context), row_index, provider, id, command, activate, cx);
    }

    fn catalog_command(&self, generation: u64, row_index: usize, provider: &str, id: &str,
        command: SongContextCommand, from_double_click: bool, cx: &mut Context<Self>) {
        if generation != self.menu_generation { return; }
        Self::play_catalog_row(self.visible_song_rows(cx), row_index, provider, id, command, from_double_click, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_song_click(
        &mut self,
        generation: u64,
        row_index: usize,
        provider: &str,
        id: &str,
        click_count: usize,
        ctrl: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if generation != self.menu_generation {
            return;
        }
        let ordered: Vec<String> = self
            .visible_song_rows(cx)
            .iter()
            .map(catalog_selection_key)
            .collect();
        let key = format!("{provider}:{id}");
        self.selection.update(cx, |sel, cx| {
            if sel.click(key, ctrl, shift, &ordered) {
                cx.notify();
            }
        });
        self.song_menu_focus.focus(window, cx);
        if should_activate_double_click(click_count, ctrl, shift) {
            self.catalog_command(
                generation,
                row_index,
                provider,
                id,
                SongContextCommand::PlayNow,
                true,
                cx,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_song_right_click(
        &mut self,
        generation: u64,
        row_index: usize,
        provider: CatalogProvider,
        id: String,
        identity_ready: bool,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if generation != self.menu_generation {
            return;
        }
        self.song_menu_focus.focus(window, cx);
        let key = format!("{}:{}", provider.id(), id);
        self.selection.update(cx, |sel, cx| {
            if sel.right_click(key.clone()) {
                cx.notify();
            }
        });

        let is_multi = {
            let sel = self.selection.read(cx);
            sel.len() > 1 && sel.contains(&key)
        };
        if is_multi {
            let selected_items: Vec<CatalogItem> = {
                let sel = self.selection.read(cx);
                self.visible_song_rows(cx)
                    .iter()
                    .filter(|row| sel.contains(&catalog_selection_key(row)))
                    .cloned()
                    .collect()
            };
            if selected_items.len() > 1 {
                let menu_gen = self.menu_generation;
                self.song_menu.update(cx, |m, cx| {
                    if m.is_open() {
                        // Force fail-closed dismissal via generation mismatch, then restore
                        // `menu_gen` so subsequent single-row right-clicks remain valid.
                        m.sync_snapshot(
                            Arc::new(SongContextSnapshot {
                                generation: 0,
                                ..Default::default()
                            }),
                            cx,
                        );
                        m.sync_snapshot(
                            Arc::new(SongContextSnapshot {
                                generation: menu_gen,
                                ..Default::default()
                            }),
                            cx,
                        );
                    }
                });
                let batch_data = BatchContextMenuData::from_catalog_items(&selected_items);
                self.batch_menu
                    .update(cx, |bm, cx| bm.open_at(pos, batch_data, window, cx));
                return;
            }
        }

        self.batch_menu.update(cx, |bm, cx| bm.close(cx));
        let locale = if language(cx) {
            SongContextLocale::Chinese
        } else {
            SongContextLocale::English
        };
        let dark = self.state.dark_mode;
        let target = SongContextTarget::new(
            SongProviderId::new(provider.id()),
            TrackStableId::new(id),
            row_index,
            generation,
            SongTrackFlags::online(),
        );
        let snapshot = SongContextSnapshot {
            generation,
            locale,
            theme: SongContextTheme { dark_mode: dark },
            capabilities: catalog_menu_capabilities(locale, provider, identity_ready, cx),
            motion: MenuMotionConfig {
                motion_enabled: !crate::ui::util::reduced_motion_enabled(cx),
                reduced_motion: crate::ui::util::reduced_motion_enabled(cx),
                bright_style: crate::ui::util::bright_motion_style(cx),
            },
            ..Default::default()
        };
        self.song_menu.update(cx, |m, cx| {
            if m.snapshot().generation != generation {
                return;
            }
            m.sync_snapshot(Arc::new(snapshot), cx);
            if m.open_at(pos.x.into(), pos.y.into(), target, cx).is_ok() {
                m.focus_handle().focus(window, cx);
            }
        });
        window.refresh();
    }

    fn handle_song_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let route = cx.global::<Models>().switcher_model.read(cx).current();
        let is_song_list = matches!(route, ViewSwitchMessage::OnlineCollection(..))
            || (route == ViewSwitchMessage::OnlineSearch
                && self.state.category == SearchCategory::Songs);
        if !is_song_list {
            return;
        }

        let mods = ev.keystroke.modifiers;
        let ctrl = is_primary_modifier(mods.control, mods.platform);
        let shift = mods.shift;
        let alt = mods.alt;

        if ctrl && !shift && !alt && ev.keystroke.key.eq_ignore_ascii_case("a") {
            let ordered: Vec<String> = self
                .visible_song_rows(cx)
                .iter()
                .map(catalog_selection_key)
                .collect();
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
            if self.batch_menu.read(cx).is_open() {
                self.batch_menu.update(cx, |bm, cx| bm.close(cx));
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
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

        let ordered: Vec<String> = self
            .visible_song_rows(cx)
            .iter()
            .map(catalog_selection_key)
            .collect();
        let current = self.selection.read(cx).focus_index(&ordered);
        let row_height = crate::ui::library_table::listenfree_song_layout::compute_song_metrics(
            crate::ui::library_table::listenfree_song_layout::is_compact_width(
                (self.width - 48.0).max(0.0),
            ),
        )
        .row_height;
        let viewport_h = (self.height - 200.0).max(row_height);

        let Some(action) = crate::ui::library_table::listenfree_song_layout::resolve_song_nav_action(
            &ev.keystroke.key,
            ctrl || alt,
            current,
            ordered.len(),
            viewport_h,
            row_height,
        ) else {
            return;
        };

        match action {
            crate::ui::library_table::listenfree_song_layout::SongNavAction::MoveTo(next_idx) => {
                self.selection.update(cx, |sel, cx| {
                    if sel.navigate(next_idx, shift, &ordered) {
                        cx.notify();
                    }
                });
                if let ViewSwitchMessage::OnlineCollection(id, _) = route
                    && let Some(entry) = self.details.get(&id)
                {
                    entry
                        .scroll
                        .scroll_to_item(next_idx, ScrollStrategy::Nearest);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            crate::ui::library_table::listenfree_song_layout::SongNavAction::ActivateSelected => {
                if shift {
                    return;
                }
                if let Some(idx) = current
                    && let Some(item) = self.visible_song_rows(cx).get(idx).cloned()
                {
                    let menu_gen = self.menu_generation;
                    self.catalog_command(
                        menu_gen,
                        idx,
                        item.provider.id(),
                        &item.id,
                        SongContextCommand::PlayNow,
                        true,
                        cx,
                    );
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        }
    }

    fn handle_escape_back(&mut self, _: &EscapeBack, _window: &mut Window, cx: &mut Context<Self>) {
        if self.batch_menu.read(cx).is_open() {
            self.batch_menu.update(cx, |bm, cx| bm.close(cx));
            cx.stop_propagation();
            return;
        }
        let cleared = self.selection.update(cx, |sel, cx| {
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
    }

    fn play_catalog_row(rows: &[CatalogItem], row_index: usize, provider: &str, id: &str,
        command: SongContextCommand, from_double_click: bool, cx: &mut Context<Self>) {
        use meliora_playback::queue::QueueItemData;
        let Some(item) = rows.get(row_index).filter(|row| row.provider.id() == provider && row.id == id && row.category == CatalogCategory::Songs) else { return; };
        if command == SongContextCommand::Download {
            crate::ui::downloads::choose(vec![item.clone()],cx);return;
        }
        if command == SongContextCommand::Favorite {
            crate::ui::library::mixed_catalog::toggle_like(item.clone(),cx);
            return;
        }
        if command == SongContextCommand::AddToPlaylist {
            if let Some(track)=crate::ui::library::mixed_catalog::from_catalog(item){
                crate::ui::library::add_to_playlist::open_add_online_to_playlist(track,cx);
            }
            return;
        }
        let authorization=crate::ui::library::mixed_catalog::CatalogPlaybackAuthority::for_play(item.provider,cx);
        let make = |row: &CatalogItem| -> Option<QueueItemData> {
            if row.provider != item.provider { return None; }
            authorization.as_ref()?.queue_item(row)
        };
        let Some(data) = make(item) else {
            let message=if item.provider == CatalogProvider::Tencent &&
                !meliora_core::online_sources::lx_resolver::catalog_identity_available(item) {
                localized(language(cx), "QQ 音乐未提供完整的曲目标识或音质信息。", "QQ Music did not return complete track or quality information.")
            } else if item.provider==CatalogProvider::Bilibili {
                localized(language(cx),"请在账号设置中开启 B 站音源并登录有效账号。","Enable Bilibili in account settings and sign in with a valid account.")
            } else {
                localized(language(cx),"请先选择并连接已授权的对应音源。","Select and reconnect an authorized source first.")
            };
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(message.into()));
            return;
        };
        use crate::ui::library::context_menus;
        match command {
            SongContextCommand::PlayNow if from_double_click => {
                let replacement = context_menus::replace_on_track_activation(cx).then(|| rows.iter().filter_map(make).collect());
                cx.global::<meliora_playback::interface::PlaybackInterface>().activate_track(data, replacement);
            }
            SongContextCommand::PlayNow => context_menus::play_now(cx, data),
            SongContextCommand::PlayNext => context_menus::play_next(cx, data),
            SongContextCommand::AddToQueue => context_menus::queue_item(cx, data),
            _ => {}
        }
    }

    fn play_collection(&self, id: u64, shuffle: bool, cx: &mut Context<Self>) {
        use meliora_core::online_sources::lx_resolver::{self, LxQuality};
        use meliora_playback::interface::PlaybackInterface;
        use meliora_settings::playback::PlaybackMode;
        if !matches!(cx.global::<Models>().switcher_model.read(cx).current(),ViewSwitchMessage::OnlineCollection(route_id,_) if route_id==id){return;}
        let Some(detail) = self.details.get(&id).and_then(|entry| entry.result.as_ref()?.as_ref().ok()) else { return; };
        let items=if detail.collection.provider==CatalogProvider::Bilibili {
            collection_complete(detail).then(||{
                let authorization=crate::ui::library::mixed_catalog::CatalogPlaybackAuthority::for_play(CatalogProvider::Bilibili,cx)?;
                detail.tracks.iter().map(|row|{
                    if row.provider!=CatalogProvider::Bilibili{return None;}
                    authorization.queue_item(row)
                }).collect::<Option<Vec<_>>>()
            }).flatten()
        } else {
            let quality=LxQuality::from_setting_value(cx.global::<SettingsGlobal>().model.read(cx).playback.lx_streaming_quality.as_setting_value());
            lx_resolver::selection_for_play(detail.collection.provider).and_then(|selection|collection_queue_items(detail,&selection,quality))
        };
        let Some(items)=items else {
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(localized(language(cx),
                "歌单未完整加载或曲目身份无效，未更改现有队列。", "The collection is incomplete or contains an invalid track; the current queue was preserved.").into()));
            return;
        };
        let playback = cx.global::<PlaybackInterface>();
        // Set the mode idempotently rather than toggling a potentially stale
        // UI state. The existing playback thread shuffles the replacement.
        if shuffle { playback.set_playback_mode(PlaybackMode::Shuffle); }
        playback.replace_queue(items);
    }

    fn songs(&self, detail: Option<&DetailEntry>, cx: &mut Context<Self>) -> AnyElement {
        let rows = if let Some(entry) = detail {
            entry.visible_rows()
        } else {
            &self.rows
        };
        let zh = language(cx);
        let theme = meliora_ui_core::canvas_background::theme(cx);
        let primary = theme.text;
        let secondary = theme.text_secondary;
        let hover = theme.nav_button_hover;
        let selected_bg = theme.queue_item_selected;
        let selected_border = theme.nav_button_active_border;
        let liked_color=theme.liked_song;
        use crate::ui::components::icons::{
            LISTENFREE_HEART, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon,
        };
        use crate::ui::library_table::listenfree_song_layout as geo;
        let table_w = (self.width - if detail.is_some() { 48. } else { 8. }).max(0.);
        let tight = geo::is_compact_width(table_w);
        let m = geo::compute_song_metrics(tight);
        let title_start = m.number_width + m.cover_gap_left + m.cover_size + m.title_gap_left;
        let album_width = if tight {
            0.
        } else {
            (table_w * 0.23).max(m.album_min_width)
        };
        let title_width =
            (table_w - title_start - m.action_width - album_width - m.time_width - 16.).max(36.);
        let detail_id=detail.map(|entry|entry.id);
        let sort=detail.map(|entry|entry.sort).unwrap_or_default();
        let sort_weak=cx.weak_entity();
        let sortable_label=|column:DetailSortColumn,label:&str|{
            let weak=sort_weak.clone();
            div().id(("online-detail-sort",column as u64)).size_full().flex().items_center()
                .when(column==DetailSortColumn::Duration,|d|d.justify_end())
                .when_some(detail_id,|d,id|d.cursor_pointer().on_click(move|_,_,cx|{
                    let _=weak.update(cx,|this,cx|this.sort_detail(id,column,cx));
                }))
                .child(sort.label(column,label))
        };
        let head = div()
            .h(px(m.header_height))
            .relative()
            .text_size(px(12.))
            .text_color(secondary)
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .h_full()
                    .w(px(if tight { 18. } else { 26. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("#"),
            )
            .child(
                div()
                    .absolute()
                    .left(px(title_start))
                    .w(px(title_width))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(sortable_label(DetailSortColumn::Title,localized(zh,"歌曲 / 艺术家","Song / Artist"))),
            )
            .when(!tight, |v| {
                v.child(
                    div()
                        .absolute()
                        .left(px(title_start + title_width + m.action_width))
                        .w(px(album_width))
                        .h_full()
                        .flex()
                        .items_center()
                        .child(sortable_label(DetailSortColumn::Album,localized(zh,"专辑","Album"))),
                )
            })
            .child(
                div()
                    .absolute()
                    .right(px(8.))
                    .w(px(m.time_width))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(sortable_label(DetailSortColumn::Duration,localized(zh,"时长","Time"))),
            );
        let empty = detail.map_or_else(
            || rows.is_empty() && !self.state.busy && self.state.has_query,
            |e| e.result.is_none() || rows.is_empty(),
        );
        let error = if let Some(entry) = detail {
            match entry.result.as_ref() {
                None => localized(zh, "正在加载歌曲…", "Loading tracks…"),
                Some(Err(CatalogError::UnsupportedResponse)) => localized(
                    zh,
                    "该来源暂不支持此集合详情",
                    "This collection detail is not supported",
                ),
                Some(Err(_)) => {
                    localized(zh, "集合详情加载失败", "Could not load collection details")
                }
                Some(Ok(_)) if !entry.filter_query.is_empty()=>localized(zh,"未找到相关歌曲","No matching songs"),
                Some(Ok(_)) => localized(zh, "暂无歌曲", "No tracks"),
            }
            .to_owned()
        } else {
            self.error.clone().unwrap_or_else(|| {
                if zh {
                    format!("没有找到“{}”", self.query)
                } else {
                    format!("No results for “{}”", self.query)
                }
            })
        };
        let generation = self.menu_generation;
        let selection_entity = self.selection.clone();
        let weak = cx.entity().downgrade();
        let liked=crate::ui::library::mixed_catalog::likes_host(cx).read(cx).snapshot();
        let bili_ready=source_playback_available(CatalogProvider::Bilibili,cx);
        let download_ready=[
            (CatalogProvider::Kuwo,crate::ui::downloads::can_request(CatalogProvider::Kuwo,cx)),
            (CatalogProvider::Kugou,crate::ui::downloads::can_request(CatalogProvider::Kugou,cx)),
            (CatalogProvider::Migu,crate::ui::downloads::can_request(CatalogProvider::Migu,cx)),
            (CatalogProvider::Tencent,crate::ui::downloads::can_request(CatalogProvider::Tencent,cx)),
            (CatalogProvider::Netease,crate::ui::downloads::can_request(CatalogProvider::Netease,cx)),
            (CatalogProvider::Bilibili,crate::ui::downloads::can_request(CatalogProvider::Bilibili,cx))];
        let row_view = move |i: usize, row: &CatalogItem, fallback: Option<&str>, cx: &App| {
            let weak = weak.clone();
            let rclick_weak = weak.clone();
            let provider = row.provider;
            let track_id = row.id.clone();
            let rclick_id = track_id.clone();
            let activate_id = track_id.clone();
            let activate_weak = weak.clone();
            let next_id = track_id.clone();
            let next_weak = weak.clone();
            let identity_ready = provider == CatalogProvider::Bilibili ||
                meliora_core::online_sources::lx_resolver::catalog_identity_available(row);
            let playback_ready = if provider==CatalogProvider::Bilibili {bili_ready} else {identity_ready && meliora_core::online_sources::lx_resolver::probe_supports(provider)};
            let downloadable=identity_ready && download_ready.iter().any(|(p,ready)|*p==provider&&*ready);
            let is_liked=liked.contains(&(provider.id().to_owned(),row.id.clone()));
            let row_sel_key = catalog_selection_key(row);
            let is_selected = selection_entity.read(cx).contains(&row_sel_key);

            let d = row
                .duration_ms
                .map(|ms| format!("{}:{:02}", ms / 60000, ms / 1000 % 60))
                .unwrap_or_default();
            let cover_url = row.artwork.as_deref().or(fallback);
            let group: SharedString = format!("lf-catalog-song-{i}").into();
            let artist = if row.artist.is_empty() {
                localized(zh, "未知艺术家", "Unknown artist").to_owned()
            } else {
                row.artist.clone()
            };
            let subtitle = if tight && !row.album.is_empty() {
                format!("{} · {}", artist, row.album)
            } else {
                artist
            };
            div()
                .id(("lf-catalog-song", i))
                .group(group.clone())
                .relative()
                .w_full()
                .h(px(m.row_height))
                .rounded(px(m.row_radius))
                .border_1()
                .border_color(if is_selected {
                    selected_border
                } else {
                    Rgba::new(0.0, 0.0, 0.0, 0.0)
                })
                .text_color(primary)
                .when(is_selected, |v| v.bg(selected_bg))
                .when(!is_selected, |v| v.hover(move |v| v.bg(hover)))
                .on_mouse_down(
                    MouseButton::Right,
                    move |event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let pos = event.position;
                        let id = rclick_id.clone();
                        let _ = rclick_weak.update(cx, |catalog, cx| {
                            catalog.handle_song_right_click(
                                generation,
                                i,
                                provider,
                                id,
                                identity_ready,
                                pos,
                                window,
                                cx,
                            );
                        });
                    },
                )
                .on_click(move |event: &ClickEvent, window, cx| {
                    let mods = event.modifiers();
                    let ctrl = is_primary_modifier(mods.control, mods.platform);
                    let shift = mods.shift;
                    let click_count = event.click_count();
                    let _ = weak.update(cx, |catalog, cx| {
                        catalog.handle_song_click(
                            generation,
                            i,
                            provider.id(),
                            &track_id,
                            click_count,
                            ctrl,
                            shift,
                            window,
                            cx,
                        );
                    });
                })
                .child(
                    div()
                        .absolute()
                        .left(px(2.))
                        .h_full()
                        .w(px(m.number_width - 2.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(secondary)
                        .group_hover(group.clone(), |v| v.opacity(0.))
                        .child((i + 1).to_string()),
                )
                .child(
                    div()
                        .id(("lf-online-row-play", i))
                        .absolute()
                        .left_0()
                        .h_full()
                        .w(px(m.number_width))
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(0.)
                        .group_hover(group.clone(), |v| v.opacity(if playback_ready{1.}else{0.3}))
                        .when(playback_ready, |el| el.cursor_pointer())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = activate_weak.update(cx, |catalog, cx| {
                                let key = format!("{}:{}", provider.id(), activate_id);
                                catalog.selection.update(cx, |sel, cx| {
                                    if sel.select_single(key) {
                                        cx.notify();
                                    }
                                });
                                catalog.song_menu_focus.focus(window, cx);
                                catalog.catalog_command(
                                    generation, i, provider.id(), &activate_id, SongContextCommand::PlayNow, true, cx
                                );
                            });
                        })
                        .child(icon(LISTENFREE_PLAY).size(px(16.)).text_color(primary)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(m.number_width + m.cover_gap_left))
                        .top(px((m.row_height - m.cover_size) * 0.5))
                        .size(px(m.cover_size))
                        .rounded(px(m.cover_radius))
                        .overflow_hidden()
                        .bg(rgb(0x8597a5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            icon(LISTENFREE_MUSIC)
                                .size(px(17.))
                                .text_color(rgba(0xffffffe0)),
                        )
                        .when_some(cover_url, |v, url| {
                            v.child(div().absolute().inset_0().child(render_catalog_cover(
                                &format!("lf-row-cover-{}-{}-{i}", row.provider.id(), row.id),
                                url,
                                m.cover_size,
                                m.cover_radius,
                                128,
                            )))
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(title_start))
                        .w(px(title_width))
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(m.title_font_size))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(m.subtitle_font_size))
                                .text_color(secondary)
                                .truncate()
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(title_start + title_width))
                        .w(px(m.action_width))
                        .h_full()
                        .flex()
                        .items_center()
                        .when(!is_selected, |v| {
                            v.opacity(0.).group_hover(group, |v| v.opacity(1.))
                        })
                        .children(
                            [
                                "!bundled:icons/listenfree-download.svg",
                                if is_liked {crate::ui::components::icons::LISTENFREE_HEART_FILLED}else{LISTENFREE_HEART},
                                "!bundled:icons/listenfree-playNext.svg",
                            ]
                            .map(|glyph| {
                                let is_heart=glyph==LISTENFREE_HEART||glyph==crate::ui::components::icons::LISTENFREE_HEART_FILLED;
                                let is_download=glyph=="!bundled:icons/listenfree-download.svg";
                                let eligible = is_heart || (is_download&&downloadable) || (glyph == "!bundled:icons/listenfree-playNext.svg" && playback_ready);
                                let command=if is_heart{SongContextCommand::Favorite}else if is_download{SongContextCommand::Download}else{SongContextCommand::PlayNext};
                                let weak = next_weak.clone();
                                let track = next_id.clone();
                                div()
                                    .id(SharedString::from(format!("lf-online-row-action-{i}-{glyph}")))
                                    .w(px(m.action_width / 3.))
                                    .h(px(34.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(!eligible,|div|div.opacity(0.3))
                                    .when(eligible, |div| div.cursor_pointer().on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        let _ = weak.update(cx, |catalog, cx| catalog.catalog_command(
                                            generation, i, provider.id(), &track, command, false, cx
                                        ));
                                    }))
                                    .child(icon(glyph).size(px(18.)).text_color(if is_heart && is_liked{liked_color}else{secondary}))
                            }),
                        ),
                )
                .when(!tight, |v| {
                    v.child(
                        div()
                            .absolute()
                            .left(px(title_start + title_width + m.action_width + 8.))
                            .w(px((album_width - 16.).max(0.)))
                            .h_full()
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(secondary)
                            .child(div().w_full().truncate().child(row.album.clone())),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .right(px(8.))
                        .w(px(m.time_width))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_end()
                        .text_size(px(11.))
                        .text_color(secondary)
                        .child(d),
                )
                .into_any_element()
        };
        let list = if let Some(entry) = detail {
            let entity = cx.entity();
            let id = entry.id;
            // Original long online playlists use a virtual SongTable. No
            // per-track UI or artwork creation for rows off screen.
            uniform_list(
                ("lf-online-detail-rows", id),
                rows.len(),
                move |range, _, cx| {
                    let app: &App = cx;
                    let host = entity.read(app);
                    let Some(entry) = host.details.get(&id) else {
                        return Vec::new();
                    };
                    let Some(Ok(detail)) = entry.result.as_ref() else {
                        return Vec::new();
                    };
                    let fallback = detail.collection.artwork.as_deref();
                    range
                        .filter_map(|i| entry.visible_rows().get(i).map(|row| row_view(i, row, fallback, app)))
                        .collect()
                },
            )
            .track_scroll(&entry.scroll)
            .trailing_clearance(px(meliora_ui_core::navigation::FLOATING_ISLAND_SCROLL_CLEARANCE))
            .size_full()
            .into_any_element()
        } else {
            let app: &App = cx;
            div()
                .id("lf-song-results")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.song_scroll)
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(i, row)| row_view(i, row, None, app)),
                )
                .when(self.state.has_query, |v| v.child(self.footer.clone()))
                .into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .pt(px(if detail.is_some() { 0. } else { 56. }))
            .px(px(if detail.is_some() { 0. } else { 4. }))
            .flex()
            .flex_col()
            .child(head.flex_shrink_0())
            .child(div().flex_1().min_h(px(0.)).child(list))
            .when(empty, |v| {
                v.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(div().text_size(px(if detail.is_some_and(|entry|!entry.filter_query.is_empty()){14.}else{16.})).child(error))
                        .when(detail.is_none(), |v| {
                            v.child(div().text_size(px(12.)).text_color(secondary).child(
                                localized(
                                    zh,
                                    "换一个关键词，或切换平台和分类。",
                                    "Try another search term, provider or category.",
                                ),
                            ))
                        }),
                )
            })
            .into_any_element()
    }
    fn detail_view(&self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use crate::ui::components::{
            icons::{LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, icon},
            tooltip::build_tooltip,
        };
        use crate::ui::library::playlist_view::layout as geo;
        let zh = language(cx);
        let c = meliora_ui_core::canvas_background::theme(cx).clone();
        let Some(entry) = self.details.get(&id) else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_secondary)
                .child(localized(
                    zh,
                    "此集合已不在本次会话的缓存中",
                    "This collection is no longer in the session cache",
                ))
                .into_any_element();
        };
        let detail = entry.result.as_ref().and_then(|r| r.as_ref().ok());
        let item = detail.map(|d| &d.collection).unwrap_or(&entry.item);
        let count = detail.and_then(|d| d.total).or(item.count);
        let mut subtitle = count
            .map(|n| {
                format!(
                    "{}{}{}{}",
                    item.artist,
                    if item.artist.is_empty() { "" } else { " · " },
                    n,
                    localized(zh, " 首歌曲", " tracks")
                )
            })
            .unwrap_or_else(|| item.artist.clone());
        if let Some((n, total)) = detail.and_then(|d| {
            d.total
                .filter(|&total| total > d.tracks.len() as u64)
                .map(|total| (d.tracks.len(), total))
        }) {
            subtitle.push_str(&format!(
                " · {n}/{total} {}",
                localized(zh, "已加载", "loaded")
            ));
        }
        let cover = geo::qml_cover_size(self.width, self.height);
        let controls = geo::header_color_roles(self.state.canvas_dark);
        let disabled_hint: SharedString = localized(zh, "请先选择支持该平台的已授权音源，并完整加载歌单。", "Connect an authorized source and load the full collection first.").into();
        let complete = detail.is_some_and(|detail| collection_complete(detail) &&
            (detail.collection.provider != CatalogProvider::Tencent ||
                detail.tracks.iter().all(meliora_core::online_sources::lx_resolver::catalog_identity_available)));
        let source_ready = source_playback_available(item.provider,cx);
        let can_play = complete && source_ready;
        let play_hint: SharedString = if item.provider == CatalogProvider::Bilibili {
            localized(zh, "请先开启 B 站音源并登录有效账号。", "Enable Bilibili and sign in with a valid account first.").into()
        } else if !complete {
            localized(zh, "歌单尚未完整加载；可单独播放已验证曲目。", "The collection is incomplete; verified rows may be played individually.").into()
        } else { localized(zh, "请先连接已授权的对应音源。", "Connect an authorized source for this provider first.").into() };
        let play_label: SharedString = localized(zh, "播放全部", "Play all").into();
        let shuffle_label: SharedString = localized(zh, "随机播放", "Shuffle").into();
        let play_weak = cx.weak_entity();
        let shuffle_weak = play_weak.clone();
        use crate::ui::library::playlist_view::listenfree_header::render_ui_button;
        let play_button = render_ui_button("lf-online-collection-play-all", id as i64, play_label, can_play, controls, window, cx,
            move |cx| { let _ = play_weak.update(cx, |this, cx| this.play_collection(id, false, cx)); });
        let shuffle_button = render_ui_button("lf-online-collection-shuffle", id as i64, shuffle_label, can_play, controls, window, cx,
            move |cx| { let _ = shuffle_weak.update(cx, |this, cx| this.play_collection(id, true, cx)); });
        let saved_key=SavedKey::from_item(item);
        // Use the verified current detail identity; a provider result may not
        // replace the identity of the route that requested it.
        let identity_ok=saved_key.is_some() && saved_key == SavedKey::from_item(&entry.item);
        let saved = saved_key.as_ref().is_some_and(|k| self.saved_catalog.read(cx).contains(k));
        let can_save = identity_ok && self.saved_catalog.read(cx).can_mutate();
        let saved_label: SharedString = if saved {
            localized(zh,"取消收藏","Remove favorite")
        } else { localized(zh,"收藏","Save collection") }.into();
        let save_item = item.clone();
        let save_weak = cx.weak_entity();
        let heart=div().id("lf-online-collection-save").size(px(36.)).rounded_full()
            .flex().items_center().justify_center()
            .tooltip(build_tooltip(saved_label))
            .when(!can_save, |d|d.opacity(0.38))
            .when(can_save, |d|d.cursor_pointer().hover(|s|s.bg(rgba(0x80808028)))
                .on_click(move |_,_,cx| {
                    let _=save_weak.update(cx, |this,cx| {
                        if !matches!(cx.global::<Models>().switcher_model.read(cx).current(),ViewSwitchMessage::OnlineCollection(route_id,_) if route_id==id){return;}
                        let Some(current)=this.details.get(&id) else{return};
                        if SavedKey::from_item(&current.item)!=SavedKey::from_item(&save_item) { return; }
                        this.saved_catalog.update(cx, |host,cx| { host.toggle(save_item.clone(),cx); });
                    });
                }))
            .child(icon(if saved {LISTENFREE_HEART_FILLED} else {LISTENFREE_HEART}).size(px(18.)).text_color(c.text));
        let can_download=complete&&crate::ui::downloads::can_request(item.provider,cx);
        let download_weak=cx.weak_entity();
        let download_button=div().id("lf-online-collection-download").size(px(36.)).rounded_full().flex().items_center().justify_center()
            .tooltip(build_tooltip(if can_download{localized(zh,"下载","Download").into()}else{disabled_hint.clone()}))
            .when(!can_download,|d|d.opacity(0.38))
            .when(can_download,|d|d.cursor_pointer().hover(|s|s.bg(rgba(0x80808028))).on_click(move|_,_,cx|{
                let _=download_weak.update(cx,|this,cx|{
                    if !matches!(cx.global::<Models>().switcher_model.read(cx).current(),ViewSwitchMessage::OnlineCollection(route_id,_) if route_id==id){return;}
                    let Some(detail)=this.details.get(&id).and_then(|entry|entry.result.as_ref()?.as_ref().ok())else{return;};
                    if collection_complete(detail){crate::ui::downloads::choose(detail.tracks.clone(),cx);}
                });
            })).child(icon("!bundled:icons/listenfree-download.svg").size(px(18.)).text_color(c.text));

        let detail_route = cx.global::<Models>().switcher_model.read(cx).current();
        let hide_detail_cover =
            crate::ui::library::collection_morph::is_target_cover_hidden(detail_route, cx);
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(20.))
                    .left(px(32.))
                    .right(px(32.))
                    .h(px(cover + 40.))
                    .child(
                        div()
                            .absolute()
                            .top(px(20.))
                            .left_0()
                            .size(px(cover))
                            .rounded(px(16.))
                            .overflow_hidden()
                            .when(hide_detail_cover, |d| d.opacity(0.0))
                            .bg(rgb(0x8597a5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                icon(LISTENFREE_MUSIC)
                                    .size(px(30.))
                                    .text_color(rgba(geo::PLACEHOLDER_GLYPH_RGBA)),
                            )
                            .when_some(item.artwork.as_deref(), |v, url| {
                                v.child(div().absolute().inset_0().child(render_catalog_cover(
                                    "lf-catalog-detail-cover",
                                    url,
                                    cover,
                                    16.,
                                    640,
                                )))
                            })
                            .child(
                                canvas(|_, _, _| (), move |bounds, _, _, cx| {
                                    crate::ui::library::collection_morph::report_target_cover_bounds(
                                        detail_route,
                                        bounds,
                                        16.0,
                                        cx,
                                    );
                                })
                                .absolute()
                                .inset_0(),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(32.))
                            .left(px(cover + 20.))
                            .right_0()
                            .flex()
                            .flex_col()
                            .gap(px(7.))
                            .child(
                                div()
                                    .text_color(c.text)
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(item.title.clone()),
                            )
                            .child(
                                div()
                                    .text_color(c.text_secondary)
                                    .text_size(px(12.))
                                    .truncate()
                                    .child(subtitle),
                            )
                            .when_some(detail.and_then(|d| d.play_count), |v, n| {
                                v.child(
                                    div().text_color(c.text_secondary).text_size(px(11.)).child(
                                        format!("{}{}", n, localized(zh, " 次播放", " plays")),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(cover + 20.))
                            .bottom(px(32.))
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(div().id("lf-online-collection-play-hint").when(!can_play, |d|d.tooltip(build_tooltip(play_hint.clone()))).child(play_button))
                            .child(div().id("lf-online-collection-shuffle-hint").when(!can_play, |d|d.tooltip(build_tooltip(play_hint.clone()))).child(shuffle_button))
                            .child(download_button)
                            .child(heart),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(24.))
                    .right(px(24.))
                    .top(px(82. + cover))
                    .bottom(px(6.))
                    .child(self.songs(Some(entry), cx)),
            )
            .into_any_element()
    }
}
impl Render for OnlineCatalog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if cx.global::<Models>().switcher_model.read(cx).current()
            == ViewSwitchMessage::OnlineDiscover
        {
            return div()
                .size_full()
                .relative()
                .track_focus(&self.song_menu_focus)
                .child(self.discover.clone())
                .child(div().absolute().inset_0().child(self.song_menu.clone()))
                .into_any_element();
        }
        let weak = cx.weak_entity();
        let (width, height) = (self.width, self.height);
        let probe = div().absolute().inset_0().child(
            canvas(
                |b, _, _| (f32::from(b.size.width), f32::from(b.size.height)),
                move |_, (w, h), _, cx| {
                    if (w - width).abs() > 0.5 || (h - height).abs() > 0.5 {
                        let weak = weak.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| this.set_size(w, h, cx));
                        });
                    }
                },
            )
            .size_full(),
        );
        if let ViewSwitchMessage::OnlineCollection(id,_) =
            cx.global::<Models>().switcher_model.read(cx).current()
        {
            return div()
                .size_full()
                .relative()
                .child(probe)
                .track_focus(&self.song_menu_focus)
                .on_key_down(cx.listener(Self::handle_song_key_down))
                .on_action(cx.listener(Self::handle_escape_back))
                .child(self.detail_view(id, window, cx))
                .child(div().absolute().inset_0().child(self.song_menu.clone()))
                .child(div().absolute().inset_0().child(self.batch_menu.clone()))
                .into_any_element();
        }
        let content = if self.state.category == SearchCategory::Songs {
            self.songs(None, cx)
        } else {
            self.grid.clone().into_any_element()
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(probe)
            .track_focus(&self.song_menu_focus)
            .on_key_down(cx.listener(Self::handle_song_key_down))
            .on_action(cx.listener(Self::handle_escape_back))
            .child(content)
            .child(div().absolute().inset_0().child(self.song_menu.clone()))
            .child(div().absolute().inset_0().child(self.batch_menu.clone()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(self.toolbar.clone()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod discover_play_tests {
    use super::{CatalogProvider, CatalogCategory, CatalogItem, CatalogHome, CatalogDetail,
        DiscoverTrackContext, DiscoverCollectionId, DiscoverCollectionKind, DiscoverProviderId, discover_rows};
    fn item(provider: CatalogProvider, category: CatalogCategory, id: &str) -> CatalogItem {
        CatalogItem {source_fields:None,
            provider, category, id: id.into(), title: "Synthetic".into(),
            artist: String::new(), album: String::new(), album_id: None,
            duration_ms: None, count: None, artwork: None,
        }
    }
    #[test]
    fn collection_queue_keeps_order_and_rejects_partial_or_foreign_rows() {
        use super::{collection_complete, collection_queue_items};
        use meliora_core::{source_store::SourceSelection, online_sources::lx_resolver::LxQuality};
        // A synthetic identity exercises typed construction only. It does not
        // persist a grant, enable a source, contact a service or play media.
        let selection: SourceSelection = serde_json::from_value(serde_json::json!({
            "digest": "a".repeat(64), "activation": "b".repeat(32)
        })).unwrap();
        let wy = CatalogProvider::Netease;
        let mut detail = CatalogDetail { collection: item(wy, CatalogCategory::Playlists, "12"),
            tracks: vec![item(wy, CatalogCategory::Songs, "2"),item(wy,CatalogCategory::Songs,"1")], total: Some(2), play_count: None };
        assert!(collection_complete(&detail));
        let queue = collection_queue_items(&detail, &selection, LxQuality::Lossless).unwrap();
        use meliora_core::online_sources::lx_resolver::AuthorizedLxTrack;
        for (actual, row) in queue.iter().zip(&detail.tracks) {
            let expected = AuthorizedLxTrack::from_catalog(selection.clone(), row, LxQuality::Lossless).unwrap();
            assert_eq!(actual.get_path(), &expected.queue_marker());
            assert!(actual.get_path().to_string_lossy().starts_with("https://listenfree.invalid/lx-v1/"));
        }
        detail.total = Some(3);
        assert!(collection_queue_items(&detail, &selection, LxQuality::Lossless).is_none());
        detail.total = Some(2);
        detail.tracks[1].provider = CatalogProvider::Kuwo;
        assert!(collection_queue_items(&detail, &selection, LxQuality::Lossless).is_none());
        detail.tracks[1] = item(wy,CatalogCategory::Songs,"malformed");
        assert!(collection_queue_items(&detail, &selection, LxQuality::Lossless).is_none());
        detail.tracks.clear();
        assert!(!collection_complete(&detail));
    }
    #[test]
    fn recommendation_and_chart_context_never_mix_or_accept_wrong_provider() {
        let wy = CatalogProvider::Netease;
        let home = CatalogHome {
            recommendations: Ok(vec![]), charts: Ok(vec![]),
            previews: [
                Ok(CatalogDetail { collection: item(wy, CatalogCategory::Playlists, "12"),
                    tracks: vec![item(wy, CatalogCategory::Songs, "1")], total: None, play_count: None }),
                Ok(CatalogDetail { collection: item(wy, CatalogCategory::Playlists, "13"),
                    tracks: vec![item(wy, CatalogCategory::Songs, "2")], total: None, play_count: None }),
            ],
            daily: Ok((vec![item(wy, CatalogCategory::Songs, "3")], false)),
        };
        let chart = |provider: &str, kind, id: &str| DiscoverTrackContext::ChartPreview {
            chart_id: DiscoverCollectionId::new(DiscoverProviderId::new(provider), kind, id),
        };
        let rows = |ctx: DiscoverTrackContext| discover_rows(Some(&home), &ctx);
        assert_eq!(rows(DiscoverTrackContext::DailyRecommendations)[0].id, "3");
        assert_eq!(rows(chart("wy", DiscoverCollectionKind::Chart, "12"))[0].id, "1");
        assert_eq!(rows(chart("wy", DiscoverCollectionKind::Chart, "13"))[0].id, "2");
        assert!(rows(chart("kw", DiscoverCollectionKind::Chart, "12")).is_empty());
        assert!(rows(chart("wy", DiscoverCollectionKind::Album, "12")).is_empty());
        assert!(rows(chart("wy", DiscoverCollectionKind::Chart, "99")).is_empty());
    }
}


#[cfg(test)]
mod detail_filter_tests {
    use super::{CatalogItem,CatalogProvider,CatalogCategory,CatalogDetail,DetailEntry,DetailSort,DetailSortColumn,
        OnlineCollectionKind,ViewSwitchMessage,online_detail_filter_index,online_detail_kind,is_online_search_route,collection_scroll_key};
    use gpui::UniformListScrollHandle;
    fn make(id:&str,title:&str,artist:&str,album:&str)->CatalogItem{
        CatalogItem{source_fields:None,provider:CatalogProvider::Kuwo,category:CatalogCategory::Songs,id:id.into(),title:title.into(),artist:artist.into(),album:album.into(),album_id:None,duration_ms:None,count:None,artwork:None}
    }
    #[test]
    fn persisted_online_detail_keys_ignore_display_and_distinguish_provider_kind_id(){
        let mut item=CatalogItem {source_fields:None,provider:CatalogProvider::Kuwo,category:CatalogCategory::Albums,
            id:"12345".into(),title:"Private title".into(),artist:String::new(),album:String::new(),
            album_id:None,duration_ms:None,count:None,artwork:None};
        let original=collection_scroll_key(&item);
        assert!(crate::ui::library::valid_online_scroll_key(&original));
        assert_eq!(original.len(),"online-detail/".len()+64);
        assert!(!original.contains("Private title"));
        item.title="Renamed".into();
        assert_eq!(collection_scroll_key(&item),original);
        item.id="67890".into(); assert_ne!(collection_scroll_key(&item),original);
        item.id="12345".into(); item.provider=CatalogProvider::Netease; assert_ne!(collection_scroll_key(&item),original);
        item.provider=CatalogProvider::Kuwo; item.category=CatalogCategory::Playlists; assert_ne!(collection_scroll_key(&item),original);
    }
    #[test]
    fn online_detail_filter_preserves_server_order_and_title_suggestion_rules(){
        let rows=vec![make("1","Same","Alpha","Album"),make("2","Other","同名","无损"),make("3","Same","Beta","Album")];
        let idx=online_detail_filter_index(&rows);let order=[0,1,2];
        let (filtered,s)=idx.select(&order,|i|Some(*i as i64),"same");
        assert_eq!(filtered,vec![0,2]);assert_eq!(s,vec!["Same"]);
        assert_eq!(idx.select(&order,|i|Some(*i as i64),"同名 无损"),(vec![1],vec![]));
        assert!(idx.select(&order,|i|Some(*i as i64),"missing").0.is_empty());
        assert_eq!(rows.len(),3);
        assert_eq!(online_detail_kind(CatalogCategory::Albums),Some(OnlineCollectionKind::Album));
        assert_eq!(online_detail_kind(CatalogCategory::Playlists),Some(OnlineCollectionKind::Playlist));
        assert_eq!(online_detail_kind(CatalogCategory::Songs),None);
    }
    #[test]
    fn detail_projection_keeps_full_collection_and_resets_on_query_clear(){
        let mut collection=make("42","Fixture","Owner","");
        collection.category=CatalogCategory::Playlists;
        let tracks=vec![make("1","Same","Alpha","Album"),make("2","Other","Beta","No cover"),make("3","Same","Gamma","Other")];
        let mut entry=DetailEntry{id:1,item:collection.clone(),result:Some(Ok(CatalogDetail{collection,
            tracks:tracks.clone(),total:Some(3),play_count:None})),scroll:UniformListScrollHandle::new(),pending_scroll_restore:None,
            filter_query:String::new(),sort:DetailSort::default(),projection_ready:false,filter_index:None,filtered:Vec::new(),suggestions:Vec::new()};
        assert_eq!(entry.visible_rows(),tracks);
        assert!(entry.refresh_filter("same",false));
        assert_eq!(entry.visible_rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),vec!["1","3"]);
        assert_eq!(entry.suggestions,vec!["Same"]);
        assert_eq!(entry.result.as_ref().unwrap().as_ref().unwrap().tracks,tracks);
        assert!(!entry.refresh_filter("same",false));
        assert!(entry.refresh_filter("missing",false));assert!(entry.visible_rows().is_empty());
        assert!(entry.refresh_filter("",false));assert_eq!(entry.visible_rows(),tracks);
        assert!(entry.filter_index.is_none());
        entry.sort.cycle(DetailSortColumn::Title);
        assert!(entry.refresh_filter("",true));
        assert_eq!(entry.visible_rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),vec!["2","1","3"]);
        entry.sort.cycle(DetailSortColumn::Title);
        entry.refresh_filter("",true);
        assert_eq!(entry.visible_rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),vec!["1","3","2"]);
        entry.clear_filter_data();assert!(entry.refresh_filter("",false));
        assert_eq!(entry.visible_rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),vec!["1","3","2"]);
        entry.sort.cycle(DetailSortColumn::Title);entry.refresh_filter("",true);
        assert_eq!(entry.visible_rows(),tracks);
    }
    #[test]
    fn collection_routes_never_submit_global_online_search(){
        assert!(is_online_search_route(ViewSwitchMessage::OnlineDiscover));
        assert!(is_online_search_route(ViewSwitchMessage::OnlineSearch));
        assert!(!is_online_search_route(ViewSwitchMessage::OnlineCollection(10,OnlineCollectionKind::Album)));
        assert!(!is_online_search_route(ViewSwitchMessage::OnlineCollection(11,OnlineCollectionKind::Playlist)));
        let mut songs=vec![make("1","X","A","Beta"),make("2","Z","B","Alpha"),make("3","Y","C","Alpha")];
        songs[0].duration_ms=Some(5000);songs[2].duration_ms=Some(1000);
        let mut order=vec![0,1,2];let mut sort=DetailSort::default();
        sort.cycle(DetailSortColumn::Duration);sort.order(&mut order,&songs);assert_eq!(order,vec![1,2,0]);
        sort.cycle(DetailSortColumn::Duration);order=vec![0,1,2];sort.order(&mut order,&songs);assert_eq!(order,vec![0,2,1]);
        sort.cycle(DetailSortColumn::Album);order=vec![0,1,2];sort.order(&mut order,&songs);assert_eq!(order,vec![1,2,0]);
        assert_eq!(sort.label(DetailSortColumn::Album,"Album"),"Album  ↑");
    }
}
