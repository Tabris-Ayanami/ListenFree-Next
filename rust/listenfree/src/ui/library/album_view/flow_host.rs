//! Live album library adapter for the original Cover Flow. One asynchronous
//! SQLite snapshot, stable ID routing, shared ManagedImage decode cache and
//! independent persisted album-index memory (never interpreted as grid pixels).
use super::listenfree_flow::*;
use crate::ui::{
    library::{NavigationHistory, ViewSwitchMessage},
    models::Models,
    theme::Theme,
};
use gpui::{prelude::FluentBuilder, *};
use meliora_library::{Pool, db};
use meliora_settings::SettingsGlobal;
use std::{rc::Rc, sync::Arc};

fn config(cx: &App, remembered: usize) -> FlowConfig {
    let settings = &cx.global::<SettingsGlobal>().model.read(cx).interface;
    FlowConfig {
        dark_mode: super::mosaic_host::dark_theme(cx),
        canvas_dark: meliora_ui_core::canvas_background::is_dark_canvas(cx),
        locale: FlowLocale::from_tag(&settings.language),
        reduced_motion: crate::ui::util::reduced_motion_enabled(cx),
        bright_motion_style: settings.motion_style.is_bright(),
        remember_scroll_position: settings.remember_scroll_position,
        remembered_album_index: remembered,
        ..Default::default()
    }
}

pub(crate) struct FlowHost {
    flow: Entity<ListenFreeAlbumFlow>,
    nav: Entity<NavigationHistory>,
    catalog: Arc<[FlowAlbumItem]>,
    search_keys: Arc<[String]>,
    filter: String,
    generation: u64,
    load_generation: u64,
    remembered_index: usize,
    viewport: Option<(f32, f32)>,
    load: Option<Task<()>>,
    error: bool,
    pending_collection: Option<crate::ui::library::collection_morph::Source>,
}

impl FlowHost {
    pub(crate) fn new(
        cx: &mut App,
        nav: Entity<NavigationHistory>,
        initial: Option<usize>,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let cfg = config(cx, initial.unwrap_or(layout::DEFAULT_SELECTED_INDEX));
            let weak = cx.weak_entity();
            let flow = cx.new(|cx| {
                let mut flow = ListenFreeAlbumFlow::new("listenfree-live-cover-flow", cfg, cx);
                flow.enable_native_gpu();
                flow.set_viewport_override(Some((0., 0.)), cx);
                flow.set_on_event(Some(Rc::new(move |event, cx| {
                    let _ = weak.update(cx, |this, cx| this.on_event(event, cx));
                })));
                flow
            });
            let filter = nav
                .read(cx)
                .route_filter(ViewSwitchMessage::Albums)
                .to_owned();
            cx.observe(&nav, |this, _, cx| this.reconcile_filter(cx))
                .detach();
            let settings = cx.global::<SettingsGlobal>().model.clone();
            cx.observe(&settings, |this, _, cx| this.update_config(cx))
                .detach();
            cx.observe_global::<Theme>(|this, cx| this.update_config(cx))
                .detach();
            meliora_ui_core::canvas_background::observe_palette(cx, |this, cx| {
                this.update_config(cx)
            })
            .detach();
            let scan = cx.global::<Models>().scan_state.clone();
            cx.observe(&scan, |this, scan, cx| {
                if scan.read(cx).is_complete_with_changes() {
                    this.reload(cx);
                }
            })
            .detach();
            let mut this = Self {
                flow,
                nav,
                catalog: Arc::from([]),
                search_keys: Arc::from([]),
                filter,
                generation: 0,
                load_generation: 0,
                remembered_index: cfg.remembered_album_index,
                viewport: None,
                load: None,
                error: false,
                pending_collection: None,
            };
            this.reload(cx);
            this
        })
    }

    pub(crate) fn remembered_index(&self, cx: &App) -> usize {
        let state = self.flow.read(cx).state();
        if state.selected_album_id().is_some() {
            state.selected_album_index()
        } else {
            self.remembered_index
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        let pool = cx.global::<Pool>().0.clone();
        self.load = Some(cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    db::list_mosaic_albums(&pool).await.map(|rows| {
                        let keys = rows
                            .iter()
                            .map(|(_, title, _)| title.to_lowercase())
                            .collect::<Vec<_>>();
                        let albums = rows
                            .into_iter()
                            .map(|(album_id, title, artist)| FlowAlbumItem {
                                album_id,
                                title,
                                artist,
                                color_rgb: None,
                                cover_uri: None,
                                request_artwork: true,
                            })
                            .collect::<Vec<_>>();
                        (albums, keys)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                match result {
                    Ok(Ok((rows, keys))) => {
                        this.error = false;
                        this.catalog = rows.into();
                        this.search_keys = keys.into();
                        this.publish(cx);
                    }
                    _ => {
                        this.error = true;
                        tracing::warn!("cover-flow catalog query failed");
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn reconcile_filter(&mut self, cx: &mut Context<Self>) {
        let filter = self
            .nav
            .read(cx)
            .route_filter(ViewSwitchMessage::Albums)
            .to_owned();
        if self.filter == filter {
            return;
        }
        // Original onAlbumsChanged clamps the *current index* in the
        // filtered list, and saves changes to that same index. Retain the
        // index when there are no results, and avoid carrying an unrelated
        // album's ID across an explicit filter change.
        let previous = self.remembered_index(cx);
        self.remembered_index = previous;
        self.filter = filter;
        self.publish(cx);
        if !self.flow.read(cx).state().snapshot().albums.is_empty() {
            self.flow.update(cx, |flow, cx| {
                flow.restore_navigation_state(
                    FlowNavigationState {
                        album_index: previous,
                        album_id: None,
                    },
                    cx,
                )
            });
        }
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let albums = filter_catalog(&self.catalog, &self.search_keys, &self.filter);
        let mut seen = std::collections::HashSet::new();
        let suggestions = albums
            .iter()
            .filter_map(|row| {
                (!row.title.is_empty() && seen.insert(row.title.as_str()))
                    .then(|| row.title.clone())
            })
            .take(8)
            .collect();
        let snapshot = FlowSnapshot {
            generation: self.generation,
            filter_text: self.filter.clone(),
            albums,
        };
        self.flow.update(cx, |flow, cx| {
            flow.sync_snapshot(snapshot, cx);
        });
        if !self.filter.is_empty() {
            self.nav.update(cx, |nav, cx| {
                if nav.set_route_suggestions(ViewSwitchMessage::Albums, &self.filter, suggestions) {
                    cx.notify();
                }
            });
        }
        cx.notify();
    }

    fn on_event(&mut self, event: FlowEvent, cx: &mut Context<Self>) {
        match event {
            FlowEvent::PersistAlbumIndex {
                album_index,
                album_id,
                generation,
                is_filtered: _,
            } if generation == self.generation => {
                let state = self.flow.read(cx).state();
                if state.selected_album_index() == album_index
                    && state.selected_album_id() == Some(album_id)
                {
                    self.remembered_index = album_index;
                }
            }
            event @ FlowEvent::OpenAlbumRequested { .. } => {
                let FlowEvent::OpenAlbumRequested { binding, .. } = &event else { unreachable!() };
                let state = self.flow.read(cx).state();
                if binding.generation != state.snapshot().generation
                    || binding.snapshot_token != state.snapshot_token()
                    || state
                        .snapshot()
                        .albums
                        .get(binding.album_index)
                        .map(|a| a.album_id)
                        != Some(binding.album_id)
                {
                    return;
                }
                self.pending_collection = self.viewport.and_then(|viewport|
                    crate::ui::library::collection_morph::Source::from_event(&event, viewport));
                self.nav.update(cx, |_, cx| {
                    cx.emit(ViewSwitchMessage::Release(binding.album_id, None))
                });
            }
            _ => {}
        }
    }

    pub(super) fn collection_artwork(&self,cx:&App)->crate::ui::components::managed_image::CurrentArtwork{
        self.flow.read(cx).collection_artwork()
    }

    pub(crate) fn take_collection_source(&mut self, album_id:i64) -> Option<crate::ui::library::collection_morph::Source> {
        self.pending_collection.take().filter(|source| source.album_id == album_id)
    }

    pub(crate) fn current_collection_source(&self, album_id:i64, cx:&App) -> Option<crate::ui::library::collection_morph::Source> {
        let state = self.flow.read(cx).state();
        if state.selected_album_id() != Some(album_id) { return None; }
        let event=state.activate_selected()?;
        crate::ui::library::collection_morph::Source::from_event(&event,self.viewport?)
    }

    pub(crate) fn set_collection_presentation(&mut self, blocked:bool, hidden:Option<i64>, cx:&mut Context<Self>) {
        self.flow.update(cx,|flow,cx|flow.set_collection_presentation(blocked,hidden,cx));
    }

    fn update_config(&mut self, cx: &mut Context<Self>) {
        let prev = self.flow.read(cx).state().config();
        let mut cfg = config(cx, self.remembered_index);
        cfg.viewport_width = prev.viewport_width;
        cfg.viewport_height = prev.viewport_height;
        cfg.dpr = prev.dpr;
        if prev.remember_scroll_position && !cfg.remember_scroll_position {
            self.remembered_index = 0;
            cfg.remembered_album_index = self.remembered_index;
        }
        if cfg != prev {
            self.flow.update(cx, |flow, cx| flow.sync_config(cfg, cx));
        }
    }

    fn resize(&mut self, w: f32, h: f32, cx: &mut Context<Self>) {
        if self.viewport == Some((w, h)) {
            return;
        }
        self.viewport = Some((w, h));
        self.flow
            .update(cx, |flow, cx| flow.set_viewport_override(Some((w, h)), cx));
        cx.notify();
    }
}
impl Render for FlowHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let old = self.viewport;
        let chinese = cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .language
            .starts_with("zh");
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let dims = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        if Some(dims) != old {
                            cx.defer(move |cx| {
                                let _ = weak.update(cx, |this, cx| this.resize(dims.0, dims.1, cx));
                            });
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(self.flow.clone())
            .when(self.error, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if chinese {
                            "专辑加载失败，请刷新"
                        } else {
                            "Album loading failed; refresh the library"
                        }),
                )
            })
    }
}

// QML LibraryPage.qml uses title-only case-insensitive filtering. Keep order
// and duplicate titles, and reuse the unfiltered Arc without copying.
fn filter_catalog(
    catalog: &Arc<[FlowAlbumItem]>,
    keys: &[String],
    filter: &str,
) -> Arc<[FlowAlbumItem]> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return catalog.clone();
    }
    catalog
        .iter()
        .zip(keys)
        .filter(|(_, key)| key.contains(&needle))
        .map(|(album, _)| album.clone())
        .collect::<Vec<_>>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn original_flow_filter_keeps_stable_ids_order_and_duplicate_titles() {
        let item = |album_id, title: &str, artist: &str| FlowAlbumItem {
            album_id,
            title: title.into(),
            artist: artist.into(),
            color_rgb: None,
            cover_uri: None,
            request_artwork: true,
        };
        let catalog: Arc<[FlowAlbumItem]> = vec![
            item(9, "Été", "Other"),
            item(3, "Another", "Été"),
            item(7, "ÉTÉ", "Someone"),
        ]
        .into();
        let keys = catalog
            .iter()
            .map(|r| r.title.to_lowercase())
            .collect::<Vec<_>>();
        assert!(Arc::ptr_eq(&catalog, &filter_catalog(&catalog, &keys, " ")));
        let result = filter_catalog(&catalog, &keys, " été ");
        assert_eq!(
            result.iter().map(|r| r.album_id).collect::<Vec<_>>(),
            vec![9, 7]
        );
        assert!(filter_catalog(&catalog, &keys, "someone").is_empty());
    }
}
