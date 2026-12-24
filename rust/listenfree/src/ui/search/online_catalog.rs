//! Original Discover/Search route. Metadata only; playback and collection
//! detail commands are explicitly unavailable pending the authorized source
//! host and detail controller. No automatic queries or artwork requests.
use super::listenfree_collection_results::*;
use super::listenfree_online_toolbar::{
    ListenFreeOnlineSearchFooter, ListenFreeOnlineSearchToolbars, OnlineSearchToolbarEvent,
    OnlineSearchToolbarState, SearchCategory, SearchLocale, SearchPlatform,
};
use crate::ui::{library::ViewSwitchMessage, models::Models, theme::Theme};
use gpui::{prelude::FluentBuilder, *};
use meliora_core::online_sources::catalog_search::{
    self, CatalogCategory, CatalogError, CatalogItem, CatalogProvider, PAGE_SIZE,
};
use meliora_settings::SettingsGlobal;
use std::{rc::Rc, sync::Arc};

#[derive(Clone)]
struct CatalogHost(Entity<OnlineCatalog>);
impl Global for CatalogHost {}
pub(crate) fn host(cx: &mut App) -> Entity<OnlineCatalog> {
    if let Some(host) = cx.try_global::<CatalogHost>() {
        return host.0.clone();
    }
    let entity = cx.new(OnlineCatalog::new);
    entity.update(cx, |this, cx| this.sync(cx));
    cx.set_global(CatalogHost(entity.clone()));
    entity
}
pub(crate) fn is_scope(cx: &App) -> bool {
    matches!(
        cx.global::<Models>().switcher_model.read(cx).current(),
        ViewSwitchMessage::OnlineDiscover | ViewSwitchMessage::OnlineSearch
    )
}
pub(crate) fn current_query(cx: &App) -> Option<String> {
    cx.try_global::<CatalogHost>()
        .map(|host| host.0.read(cx).query.clone())
}
pub(crate) fn submit(query: &str, cx: &mut App) {
    if !is_scope(cx) {
        return;
    }
    let query = query.trim();
    if query.is_empty() {
        return;
    }
    host(cx).update(cx, |this, cx| this.submit(query, cx));
    let nav = cx.global::<Models>().switcher_model.clone();
    nav.update(cx, |_, cx| cx.emit(ViewSwitchMessage::OnlineSearch));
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

pub struct OnlineCatalog {
    toolbar: Entity<ListenFreeOnlineSearchToolbars>,
    footer: Entity<ListenFreeOnlineSearchFooter>,
    grid: Entity<ListenFreeCollectionResults>,
    state: OnlineSearchToolbarState,
    query: String,
    rows: Vec<CatalogItem>,
    error: Option<String>,
    generation: u64,
    pending: Option<tokio::task::AbortHandle>,
    history: Vec<String>,
    width: f32,
    song_scroll: ScrollHandle,
}
impl OnlineCatalog {
    fn new(cx: &mut Context<Self>) -> Self {
        let state = OnlineSearchToolbarState::default();
        let toolbar = cx.new(|cx| ListenFreeOnlineSearchToolbars::new(state.clone(), cx));
        let footer = cx.new(|cx| ListenFreeOnlineSearchFooter::new(state.clone(), cx));
        let grid = cx.new(|cx| {
            ListenFreeCollectionResults::new(Arc::new(CollectionResultsSnapshot::default()), cx)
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
                    if this.generation == dataset_generation
                        && this.rows.iter().any(|r| {
                            r.provider.id() == item_id.provider.as_str() && r.id == item_id.id
                        })
                    {
                        this.unavailable(cx);
                    }
                });
            }))
        });
        let nav = cx.global::<Models>().switcher_model.clone();
        cx.observe(&nav, |_, _, cx| cx.notify()).detach();
        let settings = cx.global::<SettingsGlobal>().model.clone();
        cx.observe(&settings, |this, _, cx| this.sync(cx)).detach();
        cx.observe_global::<Theme>(|this, cx| this.sync(cx))
            .detach();
        Self {
            toolbar,
            footer,
            grid,
            state,
            query: String::new(),
            rows: Vec::new(),
            error: None,
            generation: 0,
            pending: None,
            history: Vec::new(),
            width: 700.,
            song_scroll: ScrollHandle::new(),
        }
    }
    fn unavailable(&self, _cx: &mut Context<Self>) {
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(cntp_i18n::tr!(
            "LISTENFREE_CATALOG_METADATA_ONLY",
            "Metadata search only; playback and online collection details are not yet connected."
        )));
    }
    fn event(&mut self, event: OnlineSearchToolbarEvent, cx: &mut Context<Self>) {
        match event {
            OnlineSearchToolbarEvent::PlatformSelected(p) => {
                if self.state.platform == p {
                    return;
                }
                self.state.platform = p;
                self.state.current_page = 1;
            }
            OnlineSearchToolbarEvent::CategorySelected(c) => {
                if self.state.category == c {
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
    fn submit(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = query.chars().take(201).collect();
        if query.chars().count() <= 200 && !query.chars().any(char::is_control) {
            self.history.retain(|s| s != query);
            self.history.insert(0, query.to_owned());
            self.history.truncate(30);
        }
        self.state.current_page = 1;
        self.request(cx);
    }
    fn request(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.pending.take() {
            p.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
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
            SearchPlatform::Wy => CatalogProvider::Netease,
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
                        this.state.page_count = p
                            .total
                            .map(|n| n.div_ceil(u64::from(PAGE_SIZE)).clamp(1, 10_000) as u32)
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
    fn sync(&mut self, cx: &mut Context<Self>) {
        let zh = language(cx);
        let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        let bg = cx.global::<Theme>().background_primary;
        let dark = bg.red * 0.2126 + bg.green * 0.7152 + bg.blue * 0.0722 < 0.5;
        self.state.locale = if zh {
            SearchLocale::Chinese
        } else {
            SearchLocale::English
        };
        self.state.dark_mode = dark;
        self.state.canvas_dark = meliora_ui_core::canvas_background::is_dark_canvas(cx);
        self.state.reduced_motion = settings.reduced_motion;
        let remember = settings.remember_scroll_position;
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
                    None,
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
                bright_style: false,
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
        cx.notify();
    }
    fn set_width(&mut self, w: f32, cx: &mut Context<Self>) {
        if !w.is_finite() || (w - self.width).abs() < 0.5 {
            return;
        }
        self.width = w;
        self.toolbar
            .update(cx, |v, cx| v.set_page_width(Some(w), cx));
        self.footer
            .update(cx, |v, cx| v.set_page_width(Some(w), cx));
        cx.notify();
    }
    fn discover(&self, cx: &mut Context<Self>) -> AnyElement {
        let zh = language(cx);
        let theme = meliora_ui_core::canvas_background::theme(cx);
        let primary = theme.text;
        let secondary = theme.text_secondary;
        let heading = move |text: &'static str| {
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(primary)
                .child(text)
        };
        let section = |title: &'static str, notice: &'static str, h: f32| {
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(heading(title))
                .child(
                    div()
                        .h(px(h))
                        .flex()
                        .justify_center()
                        .items_center()
                        .text_size(px(13.))
                        .text_color(secondary)
                        .child(notice),
                )
        };
        div()
            .id("lf-discover")
            .size_full()
            .overflow_y_scroll()
            .px(px(26.))
            .pt(px(18.))
            .pb(px(128.))
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(section(
                localized(zh, "推荐歌单", "Recommended playlists"),
                localized(zh, "暂时没有推荐歌单", "Recommendations not yet available"),
                34.,
            ))
            .child(section(
                localized(zh, "网易云榜单", "NetEase charts"),
                localized(zh, "榜单暂时无法加载", "Charts not yet available"),
                382.,
            ))
            .child(section(
                localized(zh, "每日推荐", "Daily recommendations"),
                localized(
                    zh,
                    "每日推荐暂时无法加载",
                    "Daily recommendations not yet available",
                ),
                208.,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading(localized(zh, "搜索历史", "Search history")))
                    .child(
                        div()
                            .id("clear-search-history")
                            .text_size(px(12.))
                            .cursor_pointer()
                            .text_color(secondary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.history.clear();
                                cx.notify();
                            }))
                            .child(localized(zh, "清除", "Clear")),
                    ),
            )
            .child(if self.history.is_empty() {
                div()
                    .text_size(px(12.))
                    .text_color(secondary)
                    .child(localized(
                        zh,
                        "搜索过的关键词会留在这里",
                        "Search terms appear here",
                    ))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(self.history.iter().enumerate().map(|(i, s)| {
                        let query = s.clone();
                        div()
                            .id(("search-history", i))
                            .rounded_full()
                            .h(px(32.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .text_color(primary)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| submit(&query, cx))
                            .child(s.clone())
                    }))
                    .into_any_element()
            })
            .into_any_element()
    }
    fn songs(&self, cx: &mut Context<Self>) -> AnyElement {
        let zh = language(cx);
        let theme = meliora_ui_core::canvas_background::theme(cx);
        let primary = theme.text;
        let secondary = theme.text_secondary;
        let hover = theme.nav_button_hover;
        use crate::ui::components::icons::{
            LISTENFREE_HEART, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon,
        };
        use crate::ui::library_table::listenfree_song_layout as geo;
        let table_w = (self.width - 8.).max(0.);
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
                    .child(localized(zh, "歌曲 / 艺术家", "Song / Artist")),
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
                        .child(localized(zh, "专辑", "Album")),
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
                    .child(localized(zh, "时长", "Time")),
            );
        let empty = self.rows.is_empty() && !self.state.busy && self.state.has_query;
        let error = self.error.clone().unwrap_or_else(|| {
            if zh {
                format!("没有找到“{}”", self.query)
            } else {
                format!("No results for “{}”", self.query)
            }
        });
        div()
            .absolute()
            .inset_0()
            .pt(px(56.))
            .px(px(4.))
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .id("lf-song-results")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.song_scroll)
                    .children(self.rows.iter().enumerate().map(|(i, row)| {
                        let d = row
                            .duration_ms
                            .map(|ms| format!("{}:{:02}", ms / 60000, ms / 1000 % 60))
                            .unwrap_or_default();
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
                            .text_color(primary)
                            .hover(|v| v.bg(hover))
                            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                if event.click_count() > 1 {
                                    this.unavailable(cx);
                                }
                            }))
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
                                    .absolute()
                                    .left_0()
                                    .h_full()
                                    .w(px(m.number_width))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.)
                                    .group_hover(group.clone(), |v| v.opacity(0.3))
                                    .child(icon(LISTENFREE_PLAY).size(px(16.)).text_color(primary)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(m.number_width + m.cover_gap_left))
                                    .top(px((m.row_height - m.cover_size) * 0.5))
                                    .size(px(m.cover_size))
                                    .rounded(px(m.cover_radius))
                                    .bg(rgb(0x8597a5))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        icon(LISTENFREE_MUSIC)
                                            .size(px(17.))
                                            .text_color(rgba(0xe0ffffff)),
                                    ),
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
                                    .opacity(0.)
                                    .group_hover(group, |v| v.opacity(0.3))
                                    .children(
                                        [
                                            "!bundled:icons/listenfree-download.svg",
                                            LISTENFREE_HEART,
                                            "!bundled:icons/listenfree-playNext.svg",
                                        ]
                                        .map(|glyph| {
                                            div()
                                                .w(px(m.action_width / 3.))
                                                .h(px(34.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    icon(glyph).size(px(18.)).text_color(secondary),
                                                )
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
                    }))
                    .when(self.state.has_query, |v| v.child(self.footer.clone())),
            )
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
                        .child(div().text_size(px(16.)).child(error))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(secondary)
                                .child(localized(
                                    zh,
                                    "换一个关键词，或切换平台和分类。",
                                    "Try another search term, provider or category.",
                                )),
                        ),
                )
            })
            .into_any_element()
    }
}
impl Render for OnlineCatalog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if cx.global::<Models>().switcher_model.read(cx).current()
            == ViewSwitchMessage::OnlineDiscover
        {
            return self.discover(cx);
        }
        let weak = cx.weak_entity();
        let width = self.width;
        let probe = div().absolute().inset_0().child(
            canvas(
                |b, _, _| f32::from(b.size.width),
                move |_, w, _, cx| {
                    if (w - width).abs() > 0.5 {
                        let weak = weak.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| this.set_width(w, cx));
                        });
                    }
                },
            )
            .size_full(),
        );
        let content = if self.state.category == SearchCategory::Songs {
            self.songs(cx)
        } else {
            self.grid.clone().into_any_element()
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(probe)
            .child(content)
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
