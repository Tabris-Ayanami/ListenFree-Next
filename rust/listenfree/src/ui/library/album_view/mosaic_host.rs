//! Product AppShell/SQLite/playback adapter for original AlbumMosaicPage.qml.
//! The wall is a controlled view; DB and queue identity are never derived from labels.
use super::super::{ViewSwitchMessage, context_menus};
use super::listenfree_mosaic::*;
use crate::ui::{
    models::{self, Models, PlaybackInfo},
    theme::Theme,
};
use gpui::{prelude::FluentBuilder, *};
use meliora_library::{Pool, db, types::Track};
use meliora_playback::{interface::PlaybackInterface, queue::QueueItemData};
use meliora_settings::{SettingsGlobal, interface::AlbumLayout};
use std::{rc::Rc, sync::Arc};

pub(crate) fn mosaic_active(cx: &App) -> bool {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return false;
    };
    let Some(models) = cx.try_global::<Models>() else {
        return false;
    };
    if *models.settings_open.read(cx) {
        return false;
    }
    settings.model.read(cx).interface.album_layout == AlbumLayout::Mosaic
        && models.switcher_model.read(cx).current() == ViewSwitchMessage::Albums
}
pub(crate) fn dark_theme(cx: &App) -> bool {
    let bg = cx.global::<Theme>().background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}
/// AppTheme.canvasText + canvasSecondaryText on the original dark wall.
/// Do not change the global theme or tint unrelated dialogs.
pub(crate) fn chrome_theme(cx: &App) -> Theme {
    let mut t = meliora_ui_core::canvas_background::theme(cx).clone();
    if mosaic_active(cx) || crate::ui::library::artist_detail_view::artist_backdrop_active(cx) {
        t.background_primary = rgba(0x00000000); // one full-height tint over wall, below all chrome
        t.background_secondary = rgba(0x20262b38); // original idle search capsule tint (0.22 strength)
        t.text = rgb(0xf9fbff).into();
        t.text_secondary = rgb(0xd4dce5).into();
        t.text_disabled = rgba(0xd4dce57a);
        t.border_color = rgba(0xffffff22);
        t.nav_button_hover = rgba(0xffffff10);
        t.nav_button_active = rgba(0xffffff26);
        t.nav_button_active_border = rgba(0xffffff1f);
        t.nav_button_pressed = rgba(0xffffff38);
    }
    t
}

fn config(cx: &App) -> MosaicConfig {
    let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
    MosaicConfig {
        sidebar_width: f32::from(*cx.global::<Models>().animated_sidebar_width.read(cx)) as f64,
        dark_mode: dark_theme(cx),
        locale: MosaicLocale::from_tag(&s.language),
        reduced_motion: s.reduced_motion,
        bright_motion_style: s.motion_style.is_bright(),
        show_download: true, // original SongRow keeps local download action visible but disabled
        ..Default::default()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Request {
    generation: u64,
    album_id: i64,
    token: u64,
}

pub(crate) struct MosaicHostGlobal(pub WeakEntity<AlbumMosaicHost>);
impl Global for MosaicHostGlobal {}

pub(crate) fn host(cx: &App) -> Option<Entity<AlbumMosaicHost>> {
    cx.try_global::<MosaicHostGlobal>()
        .and_then(|h| h.0.upgrade())
}
pub(crate) fn can_close(cx: &App) -> bool {
    mosaic_active(cx)
        && !*cx.global::<Models>().immersive.read(cx)
        && host(cx).is_some_and(|h| {
            h.read(cx).wall.as_ref().is_some_and(|w| {
                let state = w.read(cx).state();
                state.selection().is_some() || state.context_menu().is_some()
            })
        })
}
pub(crate) fn close_top(cx: &mut App) -> bool {
    if !can_close(cx) {
        return false;
    }
    if let Some(h) = host(cx) {
        let wall = h.read(cx).wall.clone();
        if let Some(w) = wall {
            return w.update(cx, |w, cx| w.close_top(cx));
        }
    }
    false
}

pub(crate) struct AlbumMosaicHost {
    wall: Option<Entity<ListenFreeAlbumMosaic>>,
    catalog_generation: u64,
    mount_generation: u64,
    filter: String,
    pan: (f64, f64),
    catalog: Arc<[MosaicAlbumItem]>,
    catalog_search: Arc<[String]>,
    tracks: Option<(Request, Arc<Vec<Track>>)>,
    catalog_task: Option<Task<()>>,
    tracks_task: Option<Task<()>>,
    error: bool,
}
impl AlbumMosaicHost {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let (nav, sidebar, scan, liked, available, settings_open) = {
                let m = cx.global::<Models>();
                (
                    m.switcher_model.clone(),
                    m.animated_sidebar_width.clone(),
                    m.scan_state.clone(),
                    m.liked_ids.clone(),
                    m.available_tracks.clone(),
                    m.settings_open.clone(),
                )
            };
            let settings = cx.global::<SettingsGlobal>().model.clone();
            let current = cx.global::<PlaybackInfo>().current_track.clone();
            cx.observe(&nav, |this, _, cx| this.reconcile(cx)).detach();
            cx.observe(&settings_open, |this, _, cx| this.reconcile(cx))
                .detach();
            cx.observe(&settings, |this, _, cx| this.reconcile(cx))
                .detach();
            cx.observe_global::<Theme>(|this, cx| this.update_config(cx))
                .detach();
            cx.observe(&sidebar, |this, _, cx| this.update_config(cx))
                .detach();
            cx.observe(&scan, |this, scan, cx| {
                if scan.read(cx).is_complete_with_changes() && this.wall.is_some() {
                    this.reload_catalog(cx);
                }
            })
            .detach();
            cx.observe(&liked, |this, _, cx| this.publish_tracks(cx))
                .detach();
            cx.observe(&available, |this, _, cx| this.publish_tracks(cx))
                .detach();
            cx.observe(&current, |this, _, cx| this.publish_tracks(cx))
                .detach();
            let mut this = Self {
                wall: None,
                catalog_generation: 0,
                mount_generation: 0,
                filter: String::new(),
                pan: (0., 0.),
                catalog: Arc::from([]),
                catalog_search: Arc::from([]),
                tracks: None,
                catalog_task: None,
                tracks_task: None,
                error: false,
            };
            this.reconcile(cx);
            this
        })
    }
    pub fn active(&self) -> bool {
        self.wall.is_some()
    }
    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let active = mosaic_active(cx);
        if !active {
            if let Some(wall) = self.wall.take() {
                self.pan = wall.read(cx).state().pan();
                self.mount_generation = self.mount_generation.wrapping_add(1);
                self.catalog_task = None;
                self.tracks_task = None;
                self.tracks = None;
                self.catalog = Arc::from([]);
                self.catalog_search = Arc::from([]);
                cx.notify();
            }
            return;
        }
        let filter = cx
            .global::<Models>()
            .switcher_model
            .read(cx)
            .route_filter(ViewSwitchMessage::Albums)
            .to_owned();
        if let Some(wall) = self.wall.clone() {
            if self.filter != filter {
                self.filter = filter;
                self.tracks = None;
                self.tracks_task = None;
                let snapshot = self.filtered_snapshot();
                wall.update(cx, |wall, cx| wall.sync_snapshot(snapshot, cx));
                self.publish_filter_suggestions(cx);
            }
            self.update_config(cx);
            return;
        }
        if self.filter != filter {
            self.pan = (0., 0.);
        }
        self.filter = filter;
        self.mount_generation = self.mount_generation.wrapping_add(1);
        let mount = self.mount_generation;
        let weak = cx.weak_entity();
        let snapshot = self.filtered_snapshot();
        let cfg = config(cx);
        let (x, y) = self.pan;
        self.wall = Some(cx.new(|cx| {
            let mut wall = ListenFreeAlbumMosaic::new(snapshot, cfg, x, y, cx);
            wall.set_destructive_commands_available(false);
            wall.set_on_event(Rc::new(move |event, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.mount_generation == mount && this.wall.is_some() {
                        this.event(event, cx);
                    }
                });
            }));
            wall
        }));
        self.reload_catalog(cx);
        cx.notify();
    }
    fn filtered_snapshot(&mut self) -> MosaicSnapshot {
        self.catalog_generation = self.catalog_generation.wrapping_add(1);
        let needle = self.filter.to_lowercase();
        let albums = if needle.is_empty() {
            self.catalog.clone()
        } else {
            self.catalog
                .iter()
                .zip(self.catalog_search.iter())
                .filter(|(_, key)| key.contains(&needle))
                .map(|(a, _)| a.clone())
                .collect::<Vec<_>>()
                .into()
        };
        MosaicSnapshot {
            generation: self.catalog_generation,
            filter_text: self.filter.clone(),
            albums,
        }
    }
    fn publish_filter_suggestions(&self,cx:&mut Context<Self>){
        if self.filter.is_empty(){return;}
        let needle=self.filter.to_lowercase();
        let mut seen=std::collections::HashSet::new();
        let rows=self.catalog.iter().zip(self.catalog_search.iter()).filter_map(|(row,key)|{
            (key.contains(&needle)&&!row.title.is_empty()&&seen.insert(row.title.as_str())).then(||row.title.clone())
        }).take(8).collect();
        let nav=cx.global::<Models>().switcher_model.clone();
        nav.update(cx,|nav,cx|{
            if nav.set_route_suggestions(ViewSwitchMessage::Albums,&self.filter,rows){cx.notify();}
        });
    }
    fn reload_catalog(&mut self, cx: &mut Context<Self>) {
        let pool = cx.global::<Pool>().0.clone();
        let mount = self.mount_generation;
        self.catalog_task = Some(cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move {
                    db::list_mosaic_albums(&pool).await.map(|rows| {
                        let search: Vec<String> = rows
                            .iter()
                            .map(|(_, title, _)| title.to_lowercase())
                            .collect();
                        let albums = rows
                            .into_iter()
                            .map(|(album_id, title, artist)| MosaicAlbumItem {
                                album_id,
                                title,
                                artist,
                                cover_uri: None,
                                request_artwork: true,
                            })
                            .collect::<Vec<_>>();
                        (albums, search)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.mount_generation != mount {
                    return;
                }
                let Some(wall) = this.wall.clone() else {
                    return;
                };
                match result {
                    Ok(Ok((rows, search))) => {
                        this.error = false;
                        this.catalog = rows.into();
                        this.catalog_search = search.into();
                        this.tracks = None;
                        this.tracks_task = None;
                        let snapshot = this.filtered_snapshot();
                        wall.update(cx, |w, cx| w.sync_snapshot(snapshot, cx));
                        this.publish_filter_suggestions(cx);
                    }
                    _ => {
                        this.error = true;
                        tracing::warn!("album wall catalog query failed");
                    }
                }
                cx.notify();
            });
        }));
    }
    fn update_config(&mut self, cx: &mut Context<Self>) {
        let Some(wall) = self.wall.clone() else {
            return;
        };
        let old = wall.read(cx).state().config();
        let mut next = config(cx);
        next.viewport_width = old.viewport_width;
        next.viewport_height = old.viewport_height;
        if old != next {
            wall.update(cx, |w, cx| w.sync_config(next, cx));
            if old.sidebar_width != next.sidebar_width || old.dark_mode != next.dark_mode {
                cx.notify();
            }
        }
    }
    fn valid(&self, req: Request, cx: &App) -> bool {
        self.wall.as_ref().is_some_and(|w| {
            let s = w.read(cx).state();
            s.snapshot().generation == req.generation
                && s.selection()
                    .is_some_and(|s| s.album_id == req.album_id && s.request_token == req.token)
        })
    }
    fn load_tracks(&mut self, req: Request, cx: &mut Context<Self>) {
        if !self.valid(req, cx) {
            return;
        }
        self.tracks = None;
        let pool = cx.global::<Pool>().0.clone();
        let mount = self.mount_generation;
        self.tracks_task = Some(cx.spawn(async move |this, cx| {
            let result = meliora_core::RUNTIME
                .spawn(async move { db::list_tracks_in_album(&pool, req.album_id).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.mount_generation != mount || !this.valid(req, cx) {
                    return;
                }
                match result {
                    Ok(Ok(tracks)) => {
                        this.tracks = Some((req, tracks));
                        this.publish_tracks(cx);
                    }
                    _ => {
                        tracing::warn!("album wall track query failed");
                        let lang = &cx
                            .global::<SettingsGlobal>()
                            .model
                            .read(cx)
                            .interface
                            .language;
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::error(
                            if lang.starts_with("zh") {
                                "专辑曲目加载失败，请重新打开。".into()
                            } else {
                                "Could not load album tracks. Open the album again.".into()
                            },
                        ));
                    }
                }
            });
        }));
    }
    fn publish_tracks(&mut self, cx: &mut Context<Self>) {
        let Some((req, tracks)) = &self.tracks else {
            return;
        };
        if !self.valid(*req, cx) {
            return;
        }
        let Some(wall) = self.wall.clone() else {
            return;
        };
        let album = wall
            .read(cx)
            .state()
            .selected_album()
            .map(|a| a.title.clone())
            .unwrap_or_default();
        let current = cx
            .global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .map(|t| t.get_path().clone());
        let ready = cx.global::<Models>().available_tracks.read(cx).clone();
        let rows: Vec<_> = tracks
            .iter()
            .map(|t| MosaicTrackItem {
                track_id: t.id,
                album_id: req.album_id,
                title: t.title.0.to_string(),
                artist: t
                    .artist_names
                    .as_ref()
                    .map(|a| a.0.to_string())
                    .unwrap_or_default(),
                album: album.clone(),
                duration_ms: (t.duration.max(0) as u64).saturating_mul(1000), // DB duration is seconds; QML rows consume milliseconds
                duration_text: None,
                local_path: Some(t.location.to_string_lossy().into_owned()),
                source: "local".into(),
                is_radio: false,
                liked: models::is_song_liked(cx, t.id).is_some(),
                is_current: current.as_ref() == Some(&t.location),
                available: ready.as_ref().is_some_and(|set| set.contains(&t.id)),
            })
            .collect();
        let snapshot = MosaicTrackSnapshot {
            generation: req.generation,
            album_id: req.album_id,
            request_token: req.token,
            tracks: rows.into(),
        };
        wall.update(cx, |w, cx| w.sync_tracks(snapshot, cx));
    }
    fn event(&mut self, ev: MosaicEvent, cx: &mut Context<Self>) {
        match ev {
            MosaicEvent::CameraChanged { pan_x, pan_y } => self.pan = (pan_x, pan_y), // passive: never echo into set_camera
            MosaicEvent::SelectionCleared { .. } => {
                if self
                    .wall
                    .as_ref()
                    .is_some_and(|w| w.read(cx).state().selection().is_none())
                {
                    self.tracks = None;
                    self.tracks_task = None;
                    cx.notify();
                }
            }
            MosaicEvent::AlbumSelected {
                album_id,
                generation,
                request_token,
                ..
            } => {
                self.load_tracks(
                    Request {
                        generation,
                        album_id,
                        token: request_token,
                    },
                    cx,
                );
                cx.notify();
            }
            MosaicEvent::PlayAllRequested {
                album_id,
                track_ids,
                generation,
                request_token,
            } => {
                if let Some(tracks) = self.valid_tracks(
                    Request {
                        generation,
                        album_id,
                        token: request_token,
                    },
                    &track_ids,
                    cx,
                ) {
                    if !tracks.is_empty() {
                        cx.global::<PlaybackInterface>()
                            .replace_queue(context_menus::queue_items_from_tracks(&tracks));
                    }
                }
            }
            MosaicEvent::TrackActivated {
                album_id,
                track_id,
                context_track_ids,
                generation,
                request_token,
                ..
            } => self.command(
                MosaicTrackCommand::PlayNow,
                Request {
                    generation,
                    album_id,
                    token: request_token,
                },
                track_id,
                &context_track_ids,
                cx,
            ),
            MosaicEvent::TrackCommandRequested {
                command,
                album_id,
                track_id,
                context_track_ids,
                generation,
                request_token,
                ..
            } => self.command(
                command,
                Request {
                    generation,
                    album_id,
                    token: request_token,
                },
                track_id,
                &context_track_ids,
                cx,
            ),
        }
    }
    fn valid_tracks(&self, req: Request, ids: &[i64], cx: &App) -> Option<Arc<Vec<Track>>> {
        if !self.valid(req, cx) {
            return None;
        }
        let (loaded, tracks) = self.tracks.as_ref()?;
        (*loaded == req && tracks.iter().map(|t| t.id).eq(ids.iter().copied()))
            .then(|| tracks.clone())
    }
    fn command(
        &self,
        command: MosaicTrackCommand,
        req: Request,
        id: i64,
        ids: &[i64],
        cx: &mut App,
    ) {
        let Some(tracks) = self.valid_tracks(req, ids, cx) else {
            return;
        };
        let Some(track) = tracks.iter().find(|t| t.id == id) else {
            return;
        };
        match command {
            MosaicTrackCommand::PlayNow => context_menus::play_from_track(cx, track, || {
                context_menus::queue_items_from_tracks(&tracks)
            }),
            MosaicTrackCommand::PlayNext => context_menus::play_track_next(cx, track),
            MosaicTrackCommand::Favorite => {
                models::toggle_like_by_id(id, models::is_song_liked(cx, id), cx)
            }
            MosaicTrackCommand::AddToQueue => {
                let item = QueueItemData::new(track.location.clone(), Some(id), track.album_id);
                item.set_known_duration(Some(track.duration));
                context_menus::queue_item(cx, item);
            }
            MosaicTrackCommand::AddToPlaylist => {
                super::super::add_to_playlist::open_add_to_playlist(vec![id], cx)
            }
            MosaicTrackCommand::EditTags => super::super::track_editor_host::open_track(cx, track),
            MosaicTrackCommand::ShowInExplorer => {
                crate::ui::util::reveal_path_for_file_manager(&track.location, cx)
            }
            MosaicTrackCommand::RemoveFromLibrary => super::super::remove_local::confirm(cx, track),
            // Disk deletion remains disabled until safe recycle-bin semantics
            // are provided, including active independent playback.
            _ => {}
        }
    }
}
impl Render for AlbumMosaicHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chinese = cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .language
            .starts_with("zh");
        let sidebar_width = *cx.global::<Models>().animated_sidebar_width.read(cx);
        let sidebar_tint = rgba(if dark_theme(cx) {
            0x101620b5
        } else {
            0x2029369a
        });
        div()
            .size_full()
            .relative()
            .when_some(self.wall.clone(), |el, wall| {
                el.child(wall).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(sidebar_width)
                        .backdrop_blur(px(12.0)) // AppShell.qml sidebarFrost, samples wall below chrome
                        .bg(sidebar_tint)
                        .occlude(),
                )
            })
            .when(self.error, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(72.))
                        .left(px(240.))
                        .text_color(rgb(0xffffff))
                        .child(if chinese {
                            "专辑加载失败，请刷新"
                        } else {
                            "Album loading failed; refresh the library"
                        }),
                )
            })
    }
}
