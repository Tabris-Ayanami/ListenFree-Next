//! Original RadioPage host: real public radio/podcast directory metadata,
//! navigation, filters, private profile favorites, and live/podcast playback.
use super::listenfree_radio::*;
use crate::ui::{
    library::{ViewSwitchMessage, context_menus},
    models::{Models, PlaybackInfo},
    theme::Theme,
};
use gpui::{prelude::FluentBuilder, *};
use meliora_core::{
    online_sources::{
        OnlineIdentity, catalog_search, radio_catalog as core,
        radio_playback::AuthorizedRadioTrack,
    },
    sync::RecoveredRwLock,
};
use meliora_playback::queue::QueueItemData;
use meliora_settings::SettingsGlobal;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
#[derive(Clone)]
struct GlobalRadio(Entity<RadioHost>);
impl Global for GlobalRadio {}
pub fn is_scope(cx: &App) -> bool {
    cx.global::<Models>().switcher_model.read(cx).current() == ViewSwitchMessage::Radio
}
pub fn host(cx: &mut App) -> Entity<RadioHost> {
    if let Some(g) = cx.try_global::<GlobalRadio>() {
        return g.0.clone();
    }
    let entity = cx.new(RadioHost::new);
    cx.set_global(GlobalRadio(entity.clone()));
    entity.update(cx, |this, cx| this.on_route(cx));
    entity
}
/// Stable favorite identity used by the original My Lists grid. No stream URL.
pub(crate) fn saved_key(row: &core::Row) -> String {
    view_id(row).canonical_key()
}

pub(crate) fn activate_saved(id: core::Identity, cx: &mut App) {
    host(cx).update(cx, |this, cx| this.open_saved(&id, cx));
}

pub(crate) fn remove_saved(id: core::Identity, cx: &mut App) {
    host(cx).update(cx, |this, cx| {
        let Some(row) = this.favorites.iter().find(|row| row.identity == id).cloned() else { return; };
        this.set_favorite(row, false, cx);
    });
}

pub fn current_query(cx: &App) -> Option<String> {
    cx.try_global::<GlobalRadio>()
        .map(|g| g.0.read(cx).filter.clone())
}
pub fn filter_text(text: &str, cx: &mut App) {
    if !is_scope(cx) {
        return;
    }
    let query = model::normalize_filter_text(text);
    host(cx).update(cx, |this, cx| this.debounce(query, cx));
}
fn core_provider(p: RadioProvider) -> core::Provider {
    match p {
        RadioProvider::Icecast => core::Provider::Icecast,
        RadioProvider::RadioBrowser => core::Provider::Browser,
        RadioProvider::Netease => core::Provider::Netease,
    }
}
fn view_provider(p: core::Provider) -> RadioProvider {
    match p {
        core::Provider::Icecast => RadioProvider::Icecast,
        core::Provider::Browser => RadioProvider::RadioBrowser,
        core::Provider::Netease => RadioProvider::Netease,
    }
}
fn view_id(row: &core::Row) -> RadioItemId {
    view_id_from_identity(&row.identity)
}
fn view_id_from_identity(i: &core::Identity) -> RadioItemId {
    match i.kind {
        core::Kind::Station => RadioItemId::station(view_provider(i.provider), i.id.clone()),
        core::Kind::Podcast => RadioItemId::podcast(i.id.clone()),
        core::Kind::Program => {
            RadioItemId::program(i.podcast.clone().unwrap_or_default(), i.id.clone())
        }
    }
}
fn current_playing_radio_id(cx: &App) -> Option<RadioItemId> {
    if !cx.has_global::<PlaybackInfo>() {
        return None;
    }
    let current = cx.global::<PlaybackInfo>().current_track.read(cx);
    let current = current.as_ref()?;
    let queue = cx.global::<Models>().queue.read(cx);
    let data = queue.data.read_recovered();
    let item = data
        .get(queue.position)
        .filter(|i| i.get_path() == current.get_path())?;
    match item.online_identity()? {
        OnlineIdentity::AuthorizedRadio(track) => Some(view_id_from_identity(&track.identity)),
        _ => None,
    }
}
fn view_row(row: &core::Row) -> RadioRow {
    let id = view_id(row);
    let mut r = match row.identity.kind {
        core::Kind::Station => RadioRow::station(id, row.title.clone()),
        core::Kind::Podcast => RadioRow::podcast(id, row.title.clone(), row.programs),
        core::Kind::Program => RadioRow::program(id, row.title.clone(), row.duration),
    };
    r.artist = row.artist.clone();
    r.tags = row.tags.clone();
    r.codec = row.codec.clone();
    r.bitrate_kbps = row.bitrate;
    if row.identity.kind == core::Kind::Program {
        r.album = row.tags.clone();
    }
    r.artwork = row
        .artwork
        .as_deref()
        .filter(|u| catalog_search::catalog_cover_url(u).is_some())
        .map(|_| RadioArtworkToken::new(r.id.canonical_key()));
    r
}
fn zh(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh")
}
fn loc(cx: &App, cn: &str, en: &str) -> String {
    if zh(cx) { cn.into() } else { en.into() }
}
#[derive(Clone)]
struct ProviderState {
    mode: RadioMode,
    category: String,
    page: u32,
    query: String,
    podcast: Option<RadioPodcastHeader>,
    return_state: Option<(u32, String, String, bool)>,
}
pub struct RadioHost {
    view: Entity<ListenFreeRadio>,
    directory: Arc<core::Directory>,
    state: RadioSnapshot,
    rows: Vec<core::Row>,
    favorites: Arc<Vec<core::Row>>,
    favorite_store_ok: bool,
    return_to_my_lists: bool,
    covers: Rc<RefCell<BTreeMap<String, String>>>,
    pending: Option<tokio::task::AbortHandle>,
    debounce_task: Option<tokio::task::AbortHandle>,
    debounce_serial: u64,
    filter: String,
    loaded: bool,
    return_state: Option<(u32, String, String, bool)>,
    providers: HashMap<RadioProvider, ProviderState>,
}
impl RadioHost {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut state = RadioSnapshot::default();
        state.capabilities.allow_station_activate = true;
        state.capabilities.allow_program_activate = true;
        state.capabilities.allow_play_next = true;
        let view = cx.new(|cx| ListenFreeRadio::new(Arc::new(state.clone()), cx));
        let favorite_result = core::load_favorites(&meliora_core::paths::data_dir());
        let favorite_store_ok = favorite_result.is_ok();
        state.capabilities.allow_favorite = favorite_store_ok;
        state.capabilities.allow_favorites_toggle = favorite_store_ok;
        let favorites = Arc::new(favorite_result.unwrap_or_default());
        let covers = Rc::new(RefCell::new(BTreeMap::<String, String>::new()));
        let covers_for_view = covers.clone();
        view.update(cx, |v, cx| {
            v.set_artwork_renderer(
                Some(Rc::new(move |r, _, _| {
                    use crate::ui::components::managed_image::{ManagedImageKey, managed_image};
                    let map = covers_for_view.borrow();
                    let url = map.get(r.resource_key)?;
                    Some(
                        managed_image(
                            ElementId::Name(r.element_key.to_owned().into()),
                            ManagedImageKey::CatalogCover(url.clone().into()),
                        )
                        .size(px(r.visual_size))
                        .rounded(px(r.corner_radius))
                        .thumb_max(r.source_pixel_size.clamp(72, 640))
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                    )
                })),
                cx,
            )
        });
        let weak = cx.weak_entity();
        view.update(cx, |v, _| {
            v.set_on_event(Rc::new(move |event, _, cx| {
                let weak = weak.clone();
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |host, cx| host.event(event, cx));
                });
            }))
        });
        let nav = cx.global::<Models>().switcher_model.clone();
        cx.observe(&nav, |this, _, cx| this.on_route(cx)).detach();
        let settings = cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&settings, |this, _, cx| this.sync(cx)).detach();
        if cx.has_global::<PlaybackInfo>() {
            let current_track = cx.global::<PlaybackInfo>().current_track.clone();
            cx.observe(&current_track, |this, _, cx| {
                if is_scope(cx) {
                    this.sync(cx);
                }
            })
            .detach();
        }
        let queue_model = cx.global::<Models>().queue.clone();
        cx.observe(&queue_model, |this, _, cx| {
            if is_scope(cx) && this.state.current_item_id != current_playing_radio_id(cx) {
                this.sync(cx);
            }
        })
        .detach();
        cx.observe_global::<Theme>(|this, cx| this.sync(cx))
            .detach();
        meliora_ui_core::canvas_background::observe_palette(cx,|this,cx| {
            if is_scope(cx) && this.state.theme.canvas_dark != meliora_ui_core::canvas_background::is_dark_canvas(cx) {
                this.sync(cx);
            }
        }).detach();
        Self {
            view,
            directory: Arc::new(core::Directory::default()),
            state,
            rows: vec![],
            favorites,
            favorite_store_ok,
            return_to_my_lists: false,
            covers,
            pending: None,
            debounce_task: None,
            debounce_serial: 0,
            filter: String::new(),
            loaded: false,
            return_state: None,
            providers: HashMap::new(),
        }
    }
    /// Shared snapshot for the original favorites grid; no per-frame file I/O
    /// or repeated copies of the collection itself.
    pub(crate) fn favorite_snapshot(&self) -> (Arc<Vec<core::Row>>, bool) {
        (self.favorites.clone(), self.favorite_store_ok)
    }

    fn set_favorite(&mut self, row: core::Row, wanted: bool, cx: &mut Context<Self>) {
        if !self.favorite_store_ok { return; }
        let present = self.favorites.iter().any(|r| r.identity == row.identity);
        if present == wanted { return; }
        let mut next = self.favorites.as_ref().clone();
        next.retain(|r| r.identity != row.identity);
        if wanted { next.insert(0, row); }
        match core::save_favorites(&meliora_core::paths::data_dir(), &next) {
            Ok(()) => {
                self.favorites = Arc::new(next);
                self.state.favorites_revision = self.state.favorites_revision.wrapping_add(1);
                if is_scope(cx) && self.state.favorites_only { self.load(false, cx); }
                else { self.sync(cx); }
            }
            Err(_) => {
                let message = loc(cx, "收藏保存失败，原数据未变更", "Could not save favorites; original data unchanged");
                if !is_scope(cx) {
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(message.clone().into()));
                }
                self.state.error = Some(message);
                self.sync(cx);
            }
        }
    }

    fn queue_item_for_row(&self, row: &core::Row, cx: &App) -> Option<QueueItemData> {
        let hint = self.directory.stream_url(&row.identity);
        let track = AuthorizedRadioTrack::new(row.identity.clone(), hint)?;
        let artist = if !row.artist.trim().is_empty() {
            row.artist.clone()
        } else if !row.tags.trim().is_empty() {
            row.tags.clone()
        } else {
            loc(cx, "网络广播", "Internet radio")
        };
        QueueItemData::from_authorized_radio(
            track,
            row.title.clone(),
            artist,
            row.duration,
            row.artwork.as_deref(),
        )
    }

    fn play_row_now(&self, row: &core::Row, cx: &mut Context<Self>) {
        let Some(item) = self.queue_item_for_row(row, cx) else {
            let msg = loc(cx, "无法解析该电台条目", "Unable to play this radio entry");
            meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(msg.into()));
            return;
        };
        context_menus::play_now(cx, item);
    }

    fn play_row_next(&self, row: &core::Row, cx: &mut Context<Self>) {
        let Some(item) = self.queue_item_for_row(row, cx) else {
            return;
        };
        context_menus::play_next(cx, item);
        let msg = loc(cx, "已添加到下一首播放", "Added to play next");
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(msg.into()));
    }

    /// MyListsPage.qml activates a podcast by navigating to its RadioPage
    /// episode list; saved stations and podcast programs start playback directly.
    fn open_saved(&mut self, identity: &core::Identity, cx: &mut Context<Self>) {
        let Some(row) = self.favorites.iter().find(|r| &r.identity == identity).cloned() else { return; };
        if identity.kind != core::Kind::Podcast {
            self.play_row_now(&row, cx);
            return;
        }
        if let Some(p) = self.pending.take() { p.abort(); }
        if let Some(p) = self.debounce_task.take() { p.abort(); }
        self.debounce_serial = self.debounce_serial.wrapping_add(1);
        self.state.generation = self.state.generation.wrapping_add(1);
        self.state.provider = RadioProvider::Netease;
        self.state.mode = RadioMode::Podcast;
        self.state.selected_category.clear();
        self.state.categories = Arc::from([]);
        self.state.page = 1;
        self.state.favorites_only = false;
        self.state.filter_text.clear();
        self.filter.clear();
        self.state.active_podcast = Some(RadioPodcastHeader::new(view_id(&row), row.title));
        self.return_state = None;
        self.return_to_my_lists = true;
        self.rows.clear();
        self.state.total = None;
        self.state.has_more = false;
        self.state.error = None;
        self.state.busy = false;
        self.loaded = false;
        if is_scope(cx) { self.load(false, cx); }
        else {
            let nav = cx.global::<Models>().switcher_model.clone();
            cx.defer(move |cx| nav.update(cx, |_, cx| cx.emit(ViewSwitchMessage::Radio)));
        }
    }

    fn on_route(&mut self, cx: &mut Context<Self>) {
        if is_scope(cx) {
            if !self.loaded && !self.state.busy {
                self.load(false, cx);
            } else {
                self.sync(cx);
            }
        } else {
            if self.return_to_my_lists && cx.global::<Models>().switcher_model.read(cx).current() == ViewSwitchMessage::MyLists {
                self.return_to_my_lists = false;
                self.state.active_podcast = None;
                self.state.favorites_only = true;
                self.state.page = 1;
                self.loaded = false;
            }
            if let Some(p) = self.pending.take() {
                p.abort();
                self.state.busy = false;
                self.loaded = false;
            }
            if let Some(p) = self.debounce_task.take() {
                p.abort();
                self.filter = self.state.filter_text.clone();
                self.debounce_serial = self.debounce_serial.wrapping_add(1);
            }
        }
    }
    fn debounce(&mut self, query: String, cx: &mut Context<Self>) {
        if self.filter == query {
            return;
        }
        self.filter = query.clone();
        if let Some(p) = self.debounce_task.take() {
            p.abort();
        }
        self.debounce_serial = self.debounce_serial.wrapping_add(1);
        let serial = self.debounce_serial;
        let task = meliora_core::RUNTIME.spawn(async {
            tokio::time::sleep(Duration::from_millis(300)).await;
        });
        self.debounce_task = Some(task.abort_handle());
        cx.spawn(async move |this, cx| {
            if task.await.is_err() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                if !is_scope(cx) || this.debounce_serial != serial {
                    return;
                }
                this.debounce_task = None;
                this.state.filter_text = query;
                this.state.page = 1;
                this.load(false, cx);
            });
        })
        .detach();
    }
    fn load(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if let Some(p) = self.pending.take() {
            p.abort();
        }
        self.state.generation = self.state.generation.wrapping_add(1);
        let generation = self.state.generation;
        self.loaded = false;
        self.state.error = None;
        if self.state.favorites_only {
            let query = self.state.filter_text.to_lowercase();
            self.rows = self
                .favorites
                .iter()
                .filter(|r| {
                    r.identity.provider == core_provider(self.state.provider)
                        && (query.is_empty() || r.title.to_lowercase().contains(&query))
                })
                .cloned()
                .collect();
            self.state.total = Some(self.rows.len() as i64);
            self.state.has_more = false;
            self.state.busy = false;
            self.loaded = true;
            self.sync(cx);
            return;
        }
        self.rows.clear();
        self.state.total = None;
        self.state.has_more = false;
        self.state.busy = true;
        self.sync(cx);
        let req = core::Request {
            provider: core_provider(self.state.provider),
            podcast_mode: self.state.mode == RadioMode::Podcast,
            podcast: self.state.active_podcast.as_ref().map(|p| p.id.id.clone()),
            query: self.state.filter_text.clone(),
            category: self.state.selected_category.clone(),
            page: self.state.page,
            refresh,
        };
        let directory = self.directory.clone();
        let worker = meliora_core::RUNTIME.spawn(async move { directory.load(&req).await });
        self.pending = Some(worker.abort_handle());
        cx.spawn(async move |this, cx| {
            let r = worker.await;
            let _ = this.update(cx, |this, cx| {
                if this.state.generation != generation || !is_scope(cx) {
                    return;
                }
                this.pending = None;
                this.state.busy = false;
                match r {
                    Ok(Ok(page)) => {
                        this.state.categories = Arc::from(
                            page.categories
                                .into_iter()
                                .map(|(id, label)| RadioCategory::new(id, label))
                                .collect::<Vec<_>>(),
                        );
                        this.state.total = page.total.map(|n| n as i64);
                        this.state.has_more = page.more;
                        this.rows = page.rows;
                        this.loaded = true;
                    }
                    _ => {
                        this.state.error = Some(loc(
                            cx,
                            "目录暂时无法加载，请刷新重试",
                            "Directory unavailable; refresh to retry",
                        ));
                    }
                }
                if !this.favorite_store_ok && this.state.error.is_none() {
                    this.state.error = Some(loc(
                        cx,
                        "收藏资料无法读取，已保留原文件",
                        "Favorites could not be read; original file preserved",
                    ));
                }
                this.sync(cx);
            });
        })
        .detach();
    }
    fn event(&mut self, event: RadioEvent, cx: &mut Context<Self>) {
        if !is_scope(cx) {
            return;
        }
        match event {
            RadioEvent::ProviderSelected {
                provider,
                generation,
                ..
            } if generation == self.state.generation => {
                self.return_to_my_lists = false;
                self.providers.insert(
                    self.state.provider,
                    ProviderState {
                        mode: self.state.mode,
                        category: self.state.selected_category.clone(),
                        page: self.state.page,
                        query: self.state.filter_text.clone(),
                        podcast: self.state.active_podcast.clone(),
                        return_state: self.return_state.take(),
                    },
                );
                self.state.provider = provider;
                self.state.categories = Arc::from([]);
                if let Some(saved) = self.providers.get(&provider).cloned() {
                    self.state.mode = saved.mode;
                    self.state.selected_category = saved.category;
                    self.state.active_podcast = saved.podcast;
                    self.state.page = if saved.query == self.state.filter_text {
                        saved.page
                    } else {
                        1
                    };
                    self.return_state = saved.return_state;
                } else {
                    self.state.mode = RadioMode::Broadcast;
                    self.state.active_podcast = None;
                    self.return_state = None;
                    self.state.selected_category.clear();
                    self.state.page = 1;
                }
                self.load(false, cx);
            }
            RadioEvent::ModeSelected { mode, generation }
                if generation == self.state.generation
                    && self.state.provider == RadioProvider::Netease =>
            {
                self.return_to_my_lists = false;
                self.state.mode = mode;
                self.state.active_podcast = None;
                self.return_state = None;
                self.state.selected_category.clear();
                self.state.categories = Arc::from([]);
                self.state.page = 1;
                self.load(false, cx);
            }
            RadioEvent::CategorySelected {
                category_id,
                generation,
            } if generation == self.state.generation
                && self.state.categories.iter().any(|c| c.id == category_id) =>
            {
                self.state.selected_category = category_id;
                self.state.page = 1;
                self.load(false, cx);
            }
            RadioEvent::FavoritesToggled {
                favorites_only,
                generation,
            } if generation == self.state.generation && self.favorite_store_ok => {
                self.return_to_my_lists = false;
                self.state.favorites_only = favorites_only;
                self.state.active_podcast = None;
                self.return_state = None;
                self.load(false, cx);
            }
            RadioEvent::Refresh { generation } if generation == self.state.generation => {
                self.state.page = 1;
                self.load(true, cx);
            }
            RadioEvent::PageRequested { page, generation }
                if generation == self.state.generation
                    && !self.state.busy
                    && (page.saturating_add(1) == self.state.page
                        || (page == self.state.page.saturating_add(1) && self.state.has_more)) =>
            {
                self.state.page = page;
                self.load(false, cx);
            }
            RadioEvent::PodcastOpened {
                podcast_id,
                generation,
            } if generation == self.state.generation => {
                let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.identity.kind == core::Kind::Podcast && view_id(r) == podcast_id)
                else {
                    return;
                };
                self.return_to_my_lists = false;
                self.return_state = Some((
                    self.state.page,
                    self.state.selected_category.clone(),
                    self.state.filter_text.clone(),
                    self.state.favorites_only,
                ));
                self.state.active_podcast =
                    Some(RadioPodcastHeader::new(podcast_id, row.title.clone()));
                self.state.mode = RadioMode::Podcast;
                self.state.favorites_only = false;
                self.state.page = 1;
                self.state.selected_category.clear();
                self.load(false, cx);
            }
            RadioEvent::PodcastClosed {
                podcast_id,
                generation,
            } if generation == self.state.generation
                && self
                    .state
                    .active_podcast
                    .as_ref()
                    .is_some_and(|p| p.id == podcast_id) =>
            {
                self.state.active_podcast = None;
                if std::mem::take(&mut self.return_to_my_lists) {
                    if let Some(p) = self.pending.take() { p.abort(); }
                    self.state.busy = false;
                    self.state.favorites_only = true;
                    self.state.page = 1;
                    self.loaded = false;
                    let nav = cx.global::<Models>().switcher_model.clone();
                    cx.defer(move |cx| nav.update(cx, |history, cx| {
                        let route = if history.previous() == Some(ViewSwitchMessage::MyLists) {
                            ViewSwitchMessage::Back
                        } else { ViewSwitchMessage::MyLists };
                        cx.emit(route);
                    }));
                    return;
                }
                if let Some((page, category, query, favorites)) = self.return_state.take() {
                    self.state.page = if query == self.state.filter_text {
                        page
                    } else {
                        1
                    };
                    self.state.selected_category = category;
                    self.state.favorites_only = favorites;
                } else {
                    self.state.page = 1;
                }
                self.load(false, cx);
            }
            RadioEvent::StationActivated {
                station_id,
                generation,
            } if generation == self.state.generation => {
                let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.identity.kind == core::Kind::Station && view_id(r) == station_id)
                    .cloned()
                else {
                    return;
                };
                self.play_row_now(&row, cx);
            }
            RadioEvent::ProgramActivated {
                program_id,
                generation,
                ..
            } if generation == self.state.generation => {
                let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.identity.kind == core::Kind::Program && view_id(r) == program_id)
                    .cloned()
                else {
                    return;
                };
                self.play_row_now(&row, cx);
            }
            RadioEvent::PlayNext {
                item_id,
                generation,
                ..
            } if generation == self.state.generation => {
                let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.identity.kind != core::Kind::Podcast && view_id(r) == item_id)
                    .cloned()
                else {
                    return;
                };
                self.play_row_next(&row, cx);
            }
            RadioEvent::TrackFavorite {
                item_id,
                next_favorite,
                generation,
            } if generation == self.state.generation && self.favorite_store_ok => {
                let Some(row) = self.rows.iter().find(|r| view_id(r) == item_id).cloned() else {
                    return;
                };
                self.set_favorite(row, next_favorite, cx);
            }
            RadioEvent::FilterChanged {
                filter_text,
                generation,
            } if generation == self.state.generation => self.debounce(filter_text, cx),
            _ => {}
        }
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        let bg = cx.global::<Theme>().background_primary;
        let dark = bg.red * 0.2126 + bg.green * 0.7152 + bg.blue * 0.0722 < 0.5;
        let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        self.state.theme = RadioTheme {
            dark_mode: dark,
            canvas_dark: meliora_ui_core::canvas_background::is_dark_canvas(cx),
            accent_rgb: None,
        };
        self.state.locale = if zh(cx) {
            RadioLocale::Chinese
        } else {
            RadioLocale::English
        };
        self.state.motion = RadioMotion {
            enabled: !settings.reduced_motion,
            style: if settings.motion_style.is_bright(){RadioMotionStyle::Bright}else{RadioMotionStyle::Elegant},
            reduce_motion: settings.reduced_motion,
        };
        self.state.remember_scroll = settings.remember_scroll_position;
        self.state.favorite_keys = self
            .favorites
            .iter()
            .map(|r| view_id(r).canonical_key())
            .collect::<HashSet<_>>();
        self.state.current_item_id = current_playing_radio_id(cx);
        let rows: Vec<_> = self.rows.iter().map(view_row).collect();
        {
            let mut map = self.covers.borrow_mut();
            map.clear();
            for (r, v) in self.rows.iter().zip(&rows) {
                if let (Some(key), Some(url)) = (v.active_artwork_key(), r.artwork.as_ref()) {
                    map.insert(key.to_owned(), url.clone());
                }
            }
        }
        self.state.rows = Arc::from(rows);
        // Radio Browser's fixed original categories are available even during
        // a failed directory request and localized to current UI language.
        if self.state.provider == RadioProvider::RadioBrowser {
            self.state.categories = Arc::from([
                RadioCategory::new("", loc(cx, "全部地区", "All regions")),
                RadioCategory::new("CN", loc(cx, "中国", "China")),
                RadioCategory::new("JP", loc(cx, "日本", "Japan")),
                RadioCategory::new("US", loc(cx, "美国", "United States")),
                RadioCategory::new("GB", loc(cx, "英国", "United Kingdom")),
            ]);
        }
        self.view.update(cx, |v, cx| {
            v.sync_snapshot(Arc::new(self.state.clone()), cx)
        });
        cx.notify();
    }
}
impl Render for RadioHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.view.clone())
    }
}
