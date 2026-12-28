//! Controlled original PlaylistPage host, no user-pasted URL is fetched.
use super::listenfree_online_playlists::*;
use crate::ui::{library::ViewSwitchMessage, models::Models, theme::Theme};
use gpui::{prelude::FluentBuilder, *};
use meliora_core::online_sources::{catalog_search, playlist_catalog as core};
use meliora_settings::SettingsGlobal;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc};

#[derive(Clone)]
struct GlobalPlaylists(Entity<OnlinePlaylistHost>);
impl Global for GlobalPlaylists {}
pub fn is_scope(cx: &App) -> bool {
    cx.global::<Models>().switcher_model.read(cx).current() == ViewSwitchMessage::OnlinePlaylists
}
pub(crate) fn search_platform(cx: &App) -> crate::ui::search::listenfree_online_toolbar::SearchPlatform {
    use crate::ui::search::listenfree_online_toolbar::SearchPlatform;
    let platform = cx.try_global::<GlobalPlaylists>()
        .map(|g| g.0.read(cx).state.platform).unwrap_or_default();
    match platform {
        OnlinePlaylistProvider::Kw => SearchPlatform::Kw,
        OnlinePlaylistProvider::Kg => SearchPlatform::Kg,
        OnlinePlaylistProvider::Tx => SearchPlatform::Tx,
        OnlinePlaylistProvider::Wy => SearchPlatform::Wy,
        OnlinePlaylistProvider::Mg => SearchPlatform::Mg,
    }
}
pub fn host(cx: &mut App) -> Entity<OnlinePlaylistHost> {
    if let Some(g) = cx.try_global::<GlobalPlaylists>() {
        return g.0.clone();
    }
    let entity = cx.new(OnlinePlaylistHost::new);
    cx.set_global(GlobalPlaylists(entity.clone()));
    entity.update(cx, |this, cx| this.on_route(cx));
    entity
}
fn provider(p: OnlinePlaylistProvider) -> core::Provider {
    match p {
        OnlinePlaylistProvider::Kw => core::Provider::Kuwo,
        OnlinePlaylistProvider::Kg => core::Provider::Kugou,
        OnlinePlaylistProvider::Tx => core::Provider::Qq,
        OnlinePlaylistProvider::Wy => core::Provider::Netease,
        OnlinePlaylistProvider::Mg => core::Provider::Migu,
    }
}
fn loc(cx: &App, a: &str, b: &str) -> String {
    if cx
        .global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh")
    {
        a.into()
    } else {
        b.into()
    }
}
pub struct OnlinePlaylistHost {
    view: Entity<ListenFreeOnlinePlaylists>,
    state: OnlinePlaylistSnapshot,
    rows: Vec<core::Entry>,
    tag: String,
    tags: Vec<core::Group>,
    covers: Rc<RefCell<BTreeMap<String, String>>>,
    pending: Option<tokio::task::AbortHandle>,
    loaded: bool,
    initial_scroll:Option<f32>,
}
impl OnlinePlaylistHost {
    fn new(cx: &mut Context<Self>) -> Self {
        let state = OnlinePlaylistSnapshot::default();
        let view = cx.new(|cx| ListenFreeOnlinePlaylists::new(Arc::new(state.clone()), cx));
        let covers = Rc::new(RefCell::new(BTreeMap::<String, String>::new()));
        let c = covers.clone();
        view.update(cx, |v, cx| {
            v.set_artwork_renderer(
                Some(Rc::new(move |r, _, _| {
                    use crate::ui::components::managed_image::{ManagedImageKey, managed_image};
                    let map = c.borrow();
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
            );
        });
        let weak = cx.weak_entity();
        view.update(cx, |v, _| {
            v.set_on_event(Rc::new(move |event, _, cx| {
                let w = weak.clone();
                cx.defer(move |cx| {
                    let _ = w.update(cx, |h, cx| h.event(event, cx));
                });
            }))
        });
        let n = cx.global::<Models>().switcher_model.clone();
        cx.observe(&n, |this, _, cx| this.on_route(cx)).detach();
        let s = cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&s, |this, _, cx| this.sync(cx)).detach();
        cx.observe_global::<Theme>(|this, cx| this.sync(cx))
            .detach();
        meliora_ui_core::canvas_background::observe_palette(cx,|this,cx| {
            if is_scope(cx) && this.state.theme.canvas_dark != meliora_ui_core::canvas_background::is_dark_canvas(cx) {
                this.sync(cx);
            }
        }).detach();
        let initial_scroll=cx.global::<SettingsGlobal>().model.read(cx).interface.remember_scroll_position
            .then(||cx.global::<Models>().library_scroll_offsets.get("online-playlists").copied()).flatten()
            .filter(|y|y.is_finite());
        Self {
            view,
            state,
            rows: vec![],
            tag: String::new(),
            tags: vec![],
            covers,
            pending: None,
            loaded: false,
            initial_scroll,
        }
    }
    pub(crate) fn persisted_scroll(&self,cx:&App)->Option<f32>{
        if !self.state.remember_scroll{return None;}
        self.initial_scroll.or_else(||(!self.rows.is_empty()).then(||
            f32::from(-self.view.read(cx).scroll_handle().0.borrow().base_handle.offset().y).max(0.)))
    }
    fn on_route(&mut self, cx: &mut Context<Self>) {
        if is_scope(cx) {
            if !self.loaded && !self.state.busy {
                self.load(cx)
            } else {
                self.sync(cx)
            }
        } else {
            if let Some(p) = self.pending.take() {
                p.abort();
                self.state.busy = false;
                self.loaded = false;
                self.state.generation = self.state.generation.wrapping_add(1)
            }
            self.state.filter_open = false;
            self.state.share_open = false;
            self.sync(cx);
        }
    }
    fn reset_tag(&mut self) {
        self.tag.clear();
        self.state.selected_filter_key = format!("default:{}", DEFAULT_FILTER_KEY);
        self.state.selected_filter_label = String::new();
    }
    pub(crate) fn busy(&self)->bool { self.state.busy }
    pub(crate) fn refresh_from_favorites(&mut self, cx: &mut Context<Self>) {
        if cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::MyLists && !self.state.busy {
            self.load_catalog(true,cx);
        }
    }
    fn load(&mut self,cx:&mut Context<Self>) { self.load_catalog(false,cx); }
    fn load_catalog(&mut self, from_favorites:bool, cx: &mut Context<Self>) {
        if let Some(p) = self.pending.take() {
            p.abort()
        }
        self.state.generation = self.state.generation.wrapping_add(1);
        let generation = self.state.generation;
        self.loaded = false;
        self.rows.clear();
        self.state.busy = true;
        self.state.catalog_loaded = false;
        self.state.error.clear();
        self.sync(cx);
        cx.notify();
        let p = provider(self.state.platform);
        let hot = self.state.sort == OnlinePlaylistSort::Hot;
        let tag = self.tag.clone();
        let need_tags = p == core::Provider::Kuwo && self.tags.is_empty();
        let work = meliora_core::RUNTIME.spawn(async move {
            let (rows, tags) = tokio::join!(core::list(p, hot, &tag), async {
                if need_tags {
                    core::tags().await.ok()
                } else {
                    None
                }
            });
            (rows, tags)
        });
        self.pending = Some(work.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.state.generation != generation || (!is_scope(cx) &&
                    !(from_favorites && cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::MyLists)) {
                    return;
                }
                this.pending = None;
                this.state.busy = false;
                this.loaded = true;
                this.state.catalog_loaded = true;
                match result {
                    Ok((rows, tags)) => {
                        if let Some(t) = tags {
                            this.tags = t;
                        }
                        match rows {
                            Ok(rows) => {
                                this.rows = rows;
                                if p.detail_provider().is_none() {
                                    this.state.error = if p.supports_sort() {
                                        loc(cx, "已显示真实目录；该来源详情暂未接入", "Directory available; collection details not connected")
                                    } else {
                                        loc(cx, "已显示真实目录；该来源详情及排序暂未接入", "Directory available; details and sorting not connected")
                                    };
                                }
                            }
                            Err(_) => this.state.error = loc(cx, "此平台歌单暂不可用，请切换来源或重试", "Playlist catalog unavailable; switch source or retry"),
                        }
                    }
                    Err(_) => this.state.error = loc(cx, "目录请求未完成", "Directory request interrupted"),
                }
                if from_favorites && !is_scope(cx) {
                    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                        if this.rows.is_empty() {loc(cx,"网络歌单目录未能更新","Online playlist catalog could not be refreshed")}
                        else {loc(cx,"网络歌单目录已更新","Online playlist catalog refreshed")}.into()));
                }
                this.sync(cx);
                cx.notify();
            });
        }).detach();
    }
    fn event(&mut self, event: OnlinePlaylistEvent, cx: &mut Context<Self>) {
        if !is_scope(cx) {
            return;
        }
        match event {
            OnlinePlaylistEvent::SortSelected { sort, generation }
                if generation == self.state.generation
                    && provider(self.state.platform).supports_sort() =>
            {
                self.state.sort = sort;
                self.reset_tag();
                self.load(cx)
            }
            OnlinePlaylistEvent::PlatformSelected {
                platform,
                generation,
            } if generation == self.state.generation => {
                if self.state.platform != platform {
                    self.state.platform = platform;
                    self.reset_tag();
                    self.load(cx)
                }
            }
            OnlinePlaylistEvent::FilterPopoverChanged { open, generation }
                if generation == self.state.generation =>
            {
                self.state.filter_open = open;
                self.sync(cx)
            }
            OnlinePlaylistEvent::FilterSelected {
                group_title,
                tag_id,
                label,
                is_default,
                generation,
            } if generation == self.state.generation => {
                if is_default {
                    self.reset_tag()
                } else {
                    let found = self.tags.iter().any(|g| {
                        g.title == group_title
                            && g.tags.iter().any(|t| t.id == tag_id && t.label == label)
                    });
                    if self.state.platform != OnlinePlaylistProvider::Kw || !found {
                        return;
                    }
                    self.tag = tag_id.clone();
                    self.state.selected_filter_key =
                        OnlinePlaylistTag::new(group_title, tag_id, label.clone()).canonical_key();
                    self.state.selected_filter_label = label;
                }
                self.state.filter_open = false;
                self.load(cx)
            }
            OnlinePlaylistEvent::FilterChanged { text, generation }
                if generation == self.state.generation =>
            {
                self.state.filter_text = text;
                self.sync(cx)
            }
            OnlinePlaylistEvent::CollectionActivated { id, generation, .. }
                if generation == self.state.generation =>
            {
                if id.provider != self.state.platform || id.kind != OnlineCollectionKind::Playlist {
                    return;
                }
                if let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.id == id.stable_id)
                    .and_then(core::Entry::detail)
                {
                    crate::ui::search::online_catalog::open_collection(row, cx)
                }
            }
            OnlinePlaylistEvent::ShareOpen { generation, .. }
                if generation == self.state.generation =>
            {
                self.state.filter_open = false;
                self.state.share_open = true;
                self.sync(cx)
            }
            OnlinePlaylistEvent::ShareClose { generation }
                if generation == self.state.generation =>
            {
                self.state.share_open = false;
                self.sync(cx)
            }
            OnlinePlaylistEvent::ShareLinkSubmitted {
                source,
                link,
                generation,
            } if generation == self.state.generation && self.state.share_open => {
                let p = provider(source);
                self.state.share_open = false;
                if let Some(id) = core::share_id(p, &link) {
                    if let Some(item) = (core::Entry {
                        provider: p,
                        id,
                        title: loc(cx, "正在加载歌单", "Loading playlist"),
                        subtitle: String::new(),
                        artwork: None,
                        count: None,
                    })
                    .detail()
                    {
                        self.sync(cx);
                        crate::ui::search::online_catalog::open_collection(item, cx);
                        return;
                    }
                    self.state.error = loc(
                        cx,
                        "此来源歌单详情尚未接入",
                        "Collection details not connected for this source",
                    );
                } else {
                    self.state.error = loc(
                        cx,
                        "请输入当前平台的歌单链接或歌单 ID",
                        "Enter a playlist ID or a supported link for the selected platform",
                    )
                }
                self.sync(cx)
            }
            _ => {}
        }
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        let bg = cx.global::<Theme>().background_primary;
        let dark = bg.red * 0.2126 + bg.green * 0.7152 + bg.blue * 0.0722 < 0.5;
        let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        self.state.locale = if settings.language.starts_with("zh") {
            OnlinePlaylistLocale::ZhCn
        } else {
            OnlinePlaylistLocale::EnUs
        };
        // Original AppShell.platformNames is shared by PlaylistPage's
        // provider and share selectors and SearchPage. Stable provider IDs
        // and catalog/queue semantics never depend on display strings.
        use crate::ui::search::listenfree_online_toolbar::{PlatformNameStyle,SearchPlatform,SearchLocale};
        let style=if settings.source_original_names { PlatformNameStyle::Original }else{ PlatformNameStyle::Alias };
        let locale=if settings.language.starts_with("zh") {SearchLocale::Chinese}else{SearchLocale::English};
        self.state.platform_labels=Some([SearchPlatform::Kw,SearchPlatform::Kg,SearchPlatform::Tx,SearchPlatform::Wy,SearchPlatform::Mg]
            .map(|p|p.label(style,locale).to_owned()));
        self.state.theme = OnlinePlaylistTheme {
            dark_mode: dark,
            canvas_dark: meliora_ui_core::canvas_background::is_dark_canvas(cx),
        };
        self.state.motion = OnlinePlaylistMotion {
            enabled: !settings.reduced_motion,
            reduce_motion: settings.reduced_motion,
            style: if settings.motion_style.is_bright(){OnlinePlaylistMotionStyle::Bright}else{OnlinePlaylistMotionStyle::Elegant},
        };
        self.state.remember_scroll = settings.remember_scroll_position;
        if !self.state.remember_scroll {self.initial_scroll=None;}
        let p = provider(self.state.platform);
        self.state.capabilities.allow_sort = p.supports_sort();
        self.state.capabilities.allow_open_collection = p.detail_provider().is_some();
        self.state.filter_groups = if p == core::Provider::Kuwo {
            self.tags
                .iter()
                .map(|g| {
                    OnlinePlaylistFilterGroup::new(
                        g.title.clone(),
                        g.tags
                            .iter()
                            .map(|t| {
                                OnlinePlaylistTag::new(
                                    g.title.clone(),
                                    t.id.clone(),
                                    t.label.clone(),
                                )
                            })
                            .collect(),
                    )
                })
                .collect()
        } else {
            vec![]
        };
        if self.tag.is_empty() {
            self.state.selected_filter_label = self.state.locale.copy().default_filter.to_owned()
        }
        let mut map = self.covers.borrow_mut();
        map.clear();
        self.state.items = self
            .rows
            .iter()
            .map(|r| {
                let id = OnlinePlaylistId::playlist(self.state.platform, r.id.clone());
                let key = id.canonical_key();
                let art = r
                    .artwork
                    .as_ref()
                    .filter(|u| catalog_search::catalog_cover_url(u).is_some())
                    .and_then(|url| {
                        map.insert(key.clone(), url.clone());
                        OnlinePlaylistArtworkToken::new(key)
                    });
                OnlinePlaylistItem::new(id, r.title.clone())
                    .with_subtitle(r.subtitle.clone())
                    .with_artwork(art)
            })
            .collect();
        drop(map);
        self.view.update(cx, |v, cx| {
            v.sync_snapshot(Arc::new(self.state.clone()), cx)
        });
        if self.state.remember_scroll && self.loaded && !self.rows.is_empty() && is_scope(cx)
            && let Some(y)=self.initial_scroll.take(){
            self.view.update(cx,|view,cx|{
                let mut saved=view.save_navigation_state();
                saved.scroll_y=y.max(0.);
                view.restore_navigation_state(&saved,cx);
            });
        }
        cx.notify();
    }
}
impl Render for OnlinePlaylistHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.view.clone())
    }
}
