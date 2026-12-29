//! ListenFree-style "我的收藏" (`MyListsPage.qml`) local playlists, saved
//! online collections, radio/podcast grid and management view.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/MyListsPage.qml`
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/components/SegmentedTabBar.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `music_player_desktop/AppShell.qml` (lines 200, 1250, 1848-1878)
//! - `src/qmlbridge/collection_service.cpp` (lines 173-206)
//!
//! Data & integration contract:
//! - Construct with [`MyListsView::new`]`(cx, navigation)` where `navigation`
//!   is `Entity<NavigationHistory>`.
//! - Left-click navigation emits `ViewSwitchMessage::Playlist(id)` via
//!   `cx.defer` to avoid re-entrant view switches.
//! - Uses existing SQLite APIs (`db::list_all_playlists`,
//!   `db::list_playlist_tracks`), `Playlist`, `LibraryAccess`,
//!   `PlaylistEvent`, `announce_playlist_update`, and `ManagedImage` cache.
//!   No SQL query ever runs inside `render`.
//! - System Liked Songs (`playlist.is_liked_songs()` / `PlaylistType::System`)
//!   remains openable but cannot be renamed or deleted.
//! - Exposes `set_filter_text`, `filter_text`, `save_navigation_state`,
//!   `restore_navigation_state`, and `get_scroll_offset` for upcoming #36
//!   `AppShell` route/filter/scroll integration.
//!
//! Explicit differences / unwired backend capabilities (honestly marked):
//! - **Radio tab**: online_sources shares RadioHost's actual private favorite
//!   store, the original ArtworkTile grid and metadata filter. Opening a saved
//!   podcast navigates to the actual directory; station/program play remains
//!   explicitly unavailable until a lawful authorized audio path exists.
//!   Saved online references retain only catalog identity/display metadata and
//!   re-open from the real directory. They never authorize audio playback.
//! - **`collectionMorph`**: shared hero-flight overlay is not yet implemented
//!   in Rust/GPUI; card activation routes directly via
//!   `ViewSwitchMessage::Playlist(id)`.
//! - **First-track artwork fallback**: one indexed first-row lookup per playlist
//!   in a single SQL statement. Like PlaylistView, prefer real album artwork,
//!   otherwise use the canonical first track's embedded artwork, then the
//!   original placeholder. Never borrow the next track's cover.
//! - **Track-level playlist filtering**: joins playlist display title and
//!   subtitle, plus asynchronously checks tracks' title, artist, album with
//!   Unicode lowercase and coalesced latest-query results. No full track
//!   metadata is retained by the grid.
//! - **Popup input & confirmation**: uses the shared `Textbox` (no placeholder
//!   text API yet) and `modal()` (`ModalActive` + Escape/backdrop dismiss),
//!   with Cancel + Save buttons inside the 350×160 layout. Deletion uses the
//!   repository's two-click confirmation pattern (`sidebar/playlists.rs`).
//! - **Duplicate-name errors**: reuses `is_duplicate_playlist_name` and
//!   `playlist_name_taken_toast` and keeps the popup open so users can edit.

use futures::TryStreamExt;
use std::{cell::Cell, collections::HashSet, rc::Rc, sync::Arc, time::Instant};

use cntp_i18n::{tr, trn};
use gpui::{prelude::FluentBuilder, *};
use tracing::error;

use crate::ui::{
    app::Pool,
    components::{
        button::button,
        context::context,
        icons::{CROSS, FILE_EXPORT, LISTENFREE_MUSIC, LISTENFREE_REPEAT, PENCIL, PLUS, icon},
        managed_image::{ManagedImageKey, managed_image},
        menu::{menu, menu_item, menu_separator},
        modal::modal,
        textbox::Textbox,
        tooltip::build_tooltip,
        uniform_grid::uniform_grid,
    },
    library::{
        NavigationHistory, ViewSwitchMessage, artist_view::listenfree_grid_geometry as grid_geo,
    },
    library_access::{LibraryAccess, is_duplicate_playlist_name, playlist_name_taken_toast},
    models::{Models, PlaylistEvent},
    theme::Theme,
    util::reduced_motion_enabled,
};
use meliora_core::toasts::emit_toast;
use meliora_library::{
    db,
    playlist::{announce_playlist_update, export_playlist},
    types::{Playlist, PlaylistType},
};

#[allow(dead_code)]
pub(crate) mod layout;

use super::playlist_view::layout::{PlaylistCoverSource, select_first_track_cover};
#[cfg(feature = "online_sources")]
use super::saved_catalog::{self, SavedCatalog, SavedReference};
pub(crate) use layout::{CollectionTab, MyListsNavigationState};
#[cfg(feature = "online_sources")]
use meliora_core::online_sources::radio_catalog::{Row as RadioFavorite, Provider as RadioProvider, Kind as RadioKind};

#[cfg(feature = "online_sources")]
fn radio_source(provider: RadioProvider, zh: bool) -> &'static str {
    match provider {
        RadioProvider::Icecast => "Icecast",
        RadioProvider::Browser => "Radio Browser",
        RadioProvider::Netease => if zh { "网易云" } else { "NetEase" },
    }
}

#[cfg(feature = "online_sources")]
fn radio_subtitle(row: &RadioFavorite, zh: bool) -> SharedString {
    let kind = match (row.identity.kind, zh) {
        (RadioKind::Podcast, true) => "播客",
        (RadioKind::Station, true) => "直播",
        (RadioKind::Program, true) => "节目",
        (RadioKind::Podcast, false) => "Podcast",
        (RadioKind::Station, false) => "Live",
        (RadioKind::Program, false) => "Program",
    };
    format!("{} · {}", radio_source(row.identity.provider, zh), kind).into()
}

#[cfg(feature = "online_sources")]
fn radio_matches(row: &RadioFavorite, filter: &str, zh: bool) -> bool {
    let joined = format!("{} {} {}", row.title, row.artist, radio_source(row.identity.provider, zh));
    joined.to_lowercase().contains(&filter.trim().to_lowercase())
}

/// Snapshot row loaded off the UI thread when playlists or library contents change.
#[derive(Clone, Debug)]
struct MyListEntry {
    playlist: Playlist,
    saved_local:bool,
    /// Canonical first track cover, shared with the detail header: album
    /// artwork when present, otherwise embedded track artwork.
    cover_source: Option<PlaylistCoverSource>,
    catalog_cover: Option<String>,
}

/// Active create/rename modal state (`MyListsPage.qml:138-145`).
#[derive(Clone, Copy, Debug)]
struct NamePopupState {
    renaming_playlist_id: Option<i64>,
    #[cfg(feature = "online_sources")]
    renaming_saved_id: Option<i64>,
    pending_focus: bool,
    pending_select_all: bool,
}

#[cfg(feature = "online_sources")]
#[derive(Clone, Copy)]
enum CollectionIndex { Local(usize), Saved(usize) }
#[cfg(feature = "online_sources")]
struct CollectionGrid {
    local: Arc<Vec<MyListEntry>>,
    saved: Arc<Vec<SavedReference>>,
    order: Vec<CollectionIndex>,
}
#[cfg(feature = "online_sources")]
fn saved_subtitle(zh: bool) -> &'static str {
    if zh { "在线收藏 · 打开时更新" } else { "Online favorite · Updated when opened" }
}

/// Per-tile hover/press animation state reusing `listenfree_grid_geometry`'s
/// exact 1.025 / 0.96 / 150ms OutCubic curve and stopping frames when idle.
struct TileMotion {
    pointer: grid_geo::TileInteractionState,
    scale: f32,
    target: f32,
    transition: Option<(Instant, f32)>,
}

impl Default for TileMotion {
    fn default() -> Self {
        Self {
            pointer: grid_geo::TileInteractionState::default(),
            scale: grid_geo::SCALE_REST,
            target: grid_geo::SCALE_REST,
            transition: None,
        }
    }
}

impl TileMotion {
    fn retarget(&mut self, reduced: bool) {
        let target = grid_geo::target_tile_scale(self.pointer);
        if target == self.target {
            return;
        }
        self.target = target;
        if reduced {
            self.scale = target;
            self.transition = None;
        } else {
            self.transition = Some((Instant::now(), self.scale));
        }
    }

    fn advance(&mut self, elapsed_ms: f32, reduced: bool) -> bool {
        if reduced {
            self.scale = self.target;
            self.transition = None;
            return false;
        }
        let Some((_, from)) = self.transition else {
            return false;
        };
        let (scale, done) = grid_geo::interpolate_tile_scale(
            from,
            self.target,
            elapsed_ms,
            grid_geo::INTERACTION_DURATION_MS,
        );
        self.scale = scale;
        if done {
            self.transition = None;
            false
        } else {
            true
        }
    }
}

fn is_dark_theme(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

fn playlist_display_title(playlist: &Playlist) -> SharedString {
    if playlist.is_liked_songs() {
        tr!("LIKED_SONGS").into()
    } else if playlist.name.0.is_empty() {
        tr!("MY_LISTS_UNTITLED_PLAYLIST", "Untitled Playlist").into()
    } else {
        playlist.name.0.clone()
    }
}

fn format_playlist_subtitle(track_count: i64,saved_local:bool,cn:bool) -> SharedString {
    if saved_local {
        return if cn{format!("本地收藏 · {track_count} 首歌曲").into()}
        else{format!("Local favorite · {track_count} {}",if track_count==1{"track"}else{"tracks"}).into()};
    }
    trn!(
        "MY_LISTS_TRACK_COUNT",
        "{{count}} track",
        "{{count}} tracks",
        count = track_count
    )
    .into()
}

/// Loads all local playlists and canonical first-track artwork references
/// off the UI thread so `render` performs zero database I/O.
async fn load_playlist_entries(pool: sqlx::SqlitePool) -> sqlx::Result<Vec<MyListEntry>> {
    let playlists = db::list_all_playlists(&pool).await?;
    // One indexed first-item lookup per playlist in a single SQLite statement.
    // No allocation or transfer of every track merely to display its first cover.
    // Compare only the first indexed item of each type, never scan a playlist.
    let covers: std::collections::HashMap<i64,(Option<PlaylistCoverSource>,Option<String>,bool)> =
        sqlx::query_as::<_,(i64,Option<i64>,Option<i64>,Option<String>,bool,bool)>(
            "SELECT p.id,
                    CASE WHEN a.artwork_id IS NOT NULL THEN a.id END,
                    CASE WHEN t.artwork_id IS NOT NULL THEN t.id END,
                    oi.artwork, oi.id IS NOT NULL AND (pi.id IS NULL OR oi.position<pi.position),
                    EXISTS(SELECT 1 FROM saved_local_collection f WHERE f.playlist_id=p.id)
             FROM playlist p
             LEFT JOIN playlist_item pi ON pi.id = (
                 SELECT first.id FROM playlist_item first
                 JOIN track candidate ON candidate.id = first.track_id
                 WHERE first.playlist_id = p.id
                 ORDER BY first.position, first.id LIMIT 1
             )
             LEFT JOIN online_playlist_item oi ON oi.id = (
                 SELECT first.id FROM online_playlist_item first
                 WHERE first.playlist_id=p.id ORDER BY first.position,first.id LIMIT 1
             )
             LEFT JOIN track t ON t.id=pi.track_id
             LEFT JOIN album a ON a.id=t.album_id"
        ).fetch_all(&pool).await?.into_iter().map(|(id,album,track,art,remote,saved_local)| {
            (id,if remote{(None,art,saved_local)}else{(select_first_track_cover(album,track),None,saved_local)})
        }).collect();
    Ok(playlists
        .iter()
        .map(|playlist| MyListEntry {
            playlist: playlist.clone(),
            saved_local:covers.get(&playlist.id).is_some_and(|v|v.2),
            cover_source: covers.get(&playlist.id).and_then(|v|v.0),
            catalog_cover: covers.get(&playlist.id).and_then(|v|v.1.clone()),
        })
        .collect())
}

/// Match QML's joined title / artist / album, using Rust Unicode lowercase
/// rather than SQLite's ASCII-only lower(). Stream rows off the UI thread.
async fn matching_track_playlists(
    pool: sqlx::SqlitePool,
    filter: String,
) -> sqlx::Result<HashSet<i64>> {
    let needle = filter.trim().to_lowercase();
    let mut matched = HashSet::new();
    let mut rows = sqlx::query_as::<_, (i64, String, Option<String>, Option<String>, Option<String>)>(
        "SELECT pi.playlist_id, t.title, t.artists, a.title, a.artist_display_override
         FROM playlist_item pi JOIN track t ON t.id=pi.track_id LEFT JOIN album a ON a.id=t.album_id"
    ).fetch(&pool);
    while let Some((id, title, artists, album, album_artist)) = rows.try_next().await? {
        if matched.contains(&id) {
            continue;
        }
        let artist = artists
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .map(|v| v.join(" "))
            .filter(|s| !s.is_empty())
            .or(album_artist)
            .unwrap_or_default();
        if format!("{} {} {}", title, artist, album.unwrap_or_default())
            .to_lowercase()
            .contains(&needle)
        {
            matched.insert(id);
        }
    }
    // Catalog metadata is stored directly, not as local JSON artist credits.
    let mut rows=sqlx::query_as::<_,(i64,String,String,String)>(
        "SELECT playlist_id,title,artist,album FROM online_playlist_item"
    ).fetch(&pool);
    while let Some((id,title,artist,album))=rows.try_next().await? {
        if !matched.contains(&id) && format!("{title} {artist} {album}").to_lowercase().contains(&needle) {
            matched.insert(id);
        }
    }
    Ok(matched)
}

/// Local "我的收藏" page (`MyListsPage.qml`) backed by SQLite playlists.
pub struct MyListsView {
    entries: Arc<Vec<MyListEntry>>,
    filtered_cache: Option<Arc<Vec<MyListEntry>>>,
    local_zh:bool,
    navigation: Entity<NavigationHistory>,
    scroll: UniformListScrollHandle,
    measured_size: Option<(f32, f32)>,
    pending_measured_size: Rc<Cell<Option<(f32, f32)>>>,
    collection_tab: CollectionTab,
    filter_text: String,
    track_matches: HashSet<i64>,
    filter_generation: u64,
    filter_in_flight: bool,
    filter_queued: bool,
    restore_scroll: Option<f32>,
    reload_generation: u64,
    reload_in_flight: bool,
    reload_queued: bool,
    load_failed: bool,
    tab_indicator_progress: f32,
    tab_indicator_target: f32,
    tab_indicator_transition: Option<(Instant, f32)>,
    pending_delete_playlist: Option<i64>,
    name_popup: Option<NamePopupState>,
    name_input: Entity<Textbox>,
    page_focus: FocusHandle,
    #[cfg(feature = "online_sources")]
    radio_entries: Arc<Vec<RadioFavorite>>,
    #[cfg(feature = "online_sources")]
    radio_filtered_cache: Option<Arc<Vec<RadioFavorite>>>,
    #[cfg(feature = "online_sources")]
    radio_store_ok: bool,
    #[cfg(feature = "online_sources")]
    radio_zh: bool,
    #[cfg(feature = "online_sources")]
    saved_host: Entity<SavedCatalog>,
    #[cfg(feature = "online_sources")]
    online_directory: Entity<super::online_playlist_host::OnlinePlaylistHost>,
    #[cfg(feature = "online_sources")]
    saved_rows: Arc<Vec<SavedReference>>,
    #[cfg(feature = "online_sources")]
    saved_ready: bool,
    #[cfg(feature = "online_sources")]
    saved_failed: bool,
    #[cfg(feature = "online_sources")]
    collection_grid_cache: Option<Arc<CollectionGrid>>,
    #[cfg(feature = "online_sources")]
    popup_serial: u64,
    #[cfg(feature = "online_sources")]
    name_saving: bool,
}

impl MyListsView {
    /// Creates a new `MyListsView` wired to the shared `NavigationHistory`.
    pub fn new(cx: &mut App, navigation: Entity<NavigationHistory>) -> Entity<Self> {
        cx.new(|cx| {
            let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();
            cx.subscribe(
                &playlist_tracker,
                |this: &mut Self, _, _: &PlaylistEvent, cx| {
                    this.reload(cx);
                },
            )
            .detach();

            let scanning = cx.global::<Models>().scan_state.clone();
            cx.observe(&scanning, |this: &mut Self, event, cx| {
                if event.read(cx).is_complete_with_changes() {
                    this.reload(cx);
                }
            })
            .detach();

            let weak_self = cx.entity().downgrade();
            let name_input = Textbox::new_with_submit(cx, StyleRefinement::default(), move |cx| {
                if let Some(entity) = weak_self.upgrade() {
                    entity.update(cx, |this, cx| this.submit_name_popup(cx));
                }
            });

            let input_model = name_input.read(cx).input_model();
            cx.subscribe(&input_model, |_: &mut Self, _, _: &SharedString, cx| {
                cx.notify()
            })
            .detach();

            #[cfg(feature = "online_sources")]
            let (radio_entries, radio_store_ok, radio_zh) = {
                let radio = super::radio_host::host(cx);
                let (rows, ok) = radio.read(cx).favorite_snapshot();
                cx.observe(&radio, |this, radio, cx| {
                    let (rows, ok) = radio.read(cx).favorite_snapshot();
                    if !Arc::ptr_eq(&this.radio_entries, &rows) || this.radio_store_ok != ok {
                        this.radio_entries = rows;
                        this.radio_store_ok = ok;
                        this.radio_filtered_cache = None;
                        this.apply_pending_scroll_restore();
                        cx.notify();
                    }
                }).detach();
                let settings = cx.global::<meliora_settings::SettingsGlobal>().model.clone();
                let zh = settings.read(cx).interface.language.starts_with("zh");
                cx.observe(&settings, |this, settings, cx| {
                    let zh = settings.read(cx).interface.language.starts_with("zh");
                    if this.radio_zh != zh {
                        this.radio_zh = zh;
                        this.radio_filtered_cache = None;
                        this.collection_grid_cache = None;
                        this.apply_pending_scroll_restore();
                        cx.notify();
                    }
                }).detach();
                (rows, ok, zh)
            };
            #[cfg(feature = "online_sources")]
            let saved_host = saved_catalog::host(cx);
            #[cfg(feature = "online_sources")]
            let online_directory = super::online_playlist_host::host(cx);
            #[cfg(feature = "online_sources")]
            cx.observe(&online_directory, |_,_,cx| cx.notify()).detach();
            #[cfg(feature = "online_sources")]
            let (saved_rows, saved_ready, saved_failed) = saved_host.read(cx).snapshot();
            #[cfg(feature = "online_sources")]
            cx.observe(&saved_host, |this, host, cx| {
                let (rows, ready, failed) = host.read(cx).snapshot();
                if !Arc::ptr_eq(&this.saved_rows, &rows) || this.saved_ready != ready || this.saved_failed != failed {
                    this.saved_rows = rows;
                    this.saved_ready = ready;
                    this.saved_failed = failed;
                    this.collection_grid_cache = None;
                    this.apply_pending_scroll_restore();
                }
                // Busy state also changes menu/popup capability.
                cx.notify();
            }).detach();
            let settings=cx.global::<meliora_settings::SettingsGlobal>().model.clone();
            let lang=&settings.read(cx).interface.language;
            let local_zh=lang.is_empty()||lang.starts_with("zh");
            cx.observe(&settings,|this:&mut Self,settings,cx|{
                let lang=&settings.read(cx).interface.language;
                let zh=lang.is_empty()||lang.starts_with("zh");
                if this.local_zh!=zh{
                    this.local_zh=zh;this.filtered_cache=None;
                    #[cfg(feature="online_sources")]
                    {this.collection_grid_cache=None;}
                    cx.notify();
                }
            }).detach();
            let mut this = Self {
                entries: Arc::new(Vec::new()),
                filtered_cache: None,
                local_zh,
                navigation,
                scroll: UniformListScrollHandle::new(),
                measured_size: None,
                pending_measured_size: Rc::new(Cell::new(None)),
                collection_tab: CollectionTab::Playlists,
                filter_text: String::new(),
                track_matches: HashSet::new(),
                filter_generation: 0,
                filter_in_flight: false,
                filter_queued: false,
                restore_scroll: None,
                reload_generation: 0,
                reload_in_flight: false,
                reload_queued: false,
                load_failed: false,
                tab_indicator_progress: 0.0,
                tab_indicator_target: 0.0,
                tab_indicator_transition: None,
                pending_delete_playlist: None,
                name_popup: None,
                name_input,
                page_focus: cx.focus_handle().tab_stop(false),
                #[cfg(feature = "online_sources")]
                radio_entries,
                #[cfg(feature = "online_sources")]
                radio_filtered_cache: None,
                #[cfg(feature = "online_sources")]
                radio_store_ok,
                #[cfg(feature = "online_sources")]
                radio_zh,
                #[cfg(feature = "online_sources")]
                saved_host,
                #[cfg(feature = "online_sources")]
                online_directory,
                #[cfg(feature = "online_sources")]
                saved_rows,
                #[cfg(feature = "online_sources")]
                saved_ready,
                #[cfg(feature = "online_sources")]
                saved_failed,
                #[cfg(feature = "online_sources")]
                collection_grid_cache: None,
                #[cfg(feature = "online_sources")]
                popup_serial: 0,
                #[cfg(feature = "online_sources")]
                name_saving: false,
            };
            this.reload(cx);
            this
        })
    }

    /// Returns the current vertical scroll offset (`>= 0.0`) for scroll memory.
    pub fn get_scroll_offset(&self, _cx: &App) -> f32 {
        let offset: f32 = self.restore_scroll.unwrap_or_else(||
            (-self.scroll.0.borrow().base_handle.offset().y).into());
        offset.max(0.0)
    }

    /// Captures tab and scroll offset matching `MyListsPage.qml:15-19`.
    pub fn save_navigation_state(&self) -> MyListsNavigationState {
        MyListsNavigationState {
            tab: self.collection_tab,
            scroll_y: self.get_scroll_offset_unchecked(),
        }
    }

    fn get_scroll_offset_unchecked(&self) -> f32 {
        let offset: f32 = self.restore_scroll.unwrap_or_else(||
            (-self.scroll.0.borrow().base_handle.offset().y).into());
        offset.max(0.0)
    }

    /// Restores tab and scroll offset matching `MyListsPage.qml:16-19`.
    pub fn restore_navigation_state(
        &mut self,
        state: MyListsNavigationState,
        cx: &mut Context<Self>,
    ) {
        let changed_tab = self.collection_tab != state.tab;
        self.collection_tab = state.tab;
        if changed_tab {
            self.filter_generation = self.filter_generation.wrapping_add(1);
            self.schedule_track_filter(cx);
        }
        let target = state.tab.index() as f32;
        self.tab_indicator_progress = target;
        self.tab_indicator_target = target;
        self.tab_indicator_transition = None;
        self.restore_scroll = Some(state.scroll_y.max(0.0));
        self.apply_pending_scroll_restore();
        cx.notify();
    }

    /// Updates route-local search filter (`AppShell.qml:200, 1850`).
    pub fn set_filter_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let next = text.into().trim().to_owned();
        if self.filter_text != next {
            self.filter_text = next;
            self.track_matches.clear();
            self.filtered_cache = None;
            #[cfg(feature = "online_sources")]
            { self.radio_filtered_cache = None; self.collection_grid_cache = None; }
            self.filter_generation = self.filter_generation.wrapping_add(1);
            self.schedule_track_filter(cx);
            self.apply_pending_scroll_restore();
            cx.notify();
        }
    }

    fn schedule_track_filter(&mut self, cx: &mut Context<Self>) {
        if self.filter_text.is_empty() || self.collection_tab.is_radio() {
            self.track_matches.clear();
            self.filter_queued = false;
            return;
        }
        if self.filter_in_flight {
            self.filter_queued = true;
            return;
        }
        self.filter_in_flight = true;
        let generation = self.filter_generation;
        let filter = self.filter_text.clone();
        let pool = cx.global::<Pool>().0.clone();
        cx.spawn(async move |this, cx| {
            // Bound bursts from typing to a coalesced worker.
            cx.background_executor()
                .timer(std::time::Duration::from_millis(110))
                .await;
            let stale = this
                .update(cx, |view, _| view.filter_generation != generation)
                .unwrap_or(true);
            let result = if stale {
                None
            } else {
                Some(
                    meliora_core::RUNTIME
                        .spawn(matching_track_playlists(pool, filter))
                        .await,
                )
            };
            let _ = this.update(cx, |view, cx| {
                view.filter_in_flight = false;
                if view.filter_generation == generation {
                    match result {
                        Some(Ok(Ok(matches))) => {
                            view.track_matches = matches;
                            view.filtered_cache = None;
                            #[cfg(feature = "online_sources")]
                            { view.collection_grid_cache = None; }
                        }
                        Some(Ok(Err(err))) => tracing::warn!(%err,"my lists: track filter failed"),
                        Some(Err(err)) => tracing::warn!(?err, "my lists: filter task failed"),
                        None => {}
                    }
                    view.apply_pending_scroll_restore();
                    cx.notify();
                }
                if view.filter_queued {
                    view.filter_queued = false;
                    view.schedule_track_filter(cx);
                }
            });
        })
        .detach();
    }

    /// Current route-local search filter string.
    pub fn filter_text(&self) -> &str {
        &self.filter_text
    }

    /// Active collection tab (`Playlists` or `Radio`).
    pub fn collection_tab(&self) -> CollectionTab {
        self.collection_tab
    }

    /// Switches collection tab and resets grid scroll offset (`MyListsPage.qml:41`).
    pub fn set_collection_tab(&mut self, tab: CollectionTab, cx: &mut Context<Self>) {
        if self.collection_tab == tab {
            return;
        }
        self.collection_tab = tab;
        self.filter_generation = self.filter_generation.wrapping_add(1);
        self.schedule_track_filter(cx);
        self.pending_delete_playlist = None;
        self.restore_scroll = None;
        self.scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(0.0)));

        let target = tab.index() as f32;
        self.tab_indicator_target = target;
        if reduced_motion_enabled(cx) {
            self.tab_indicator_progress = target;
            self.tab_indicator_transition = None;
        } else {
            self.tab_indicator_transition = Some((Instant::now(), self.tab_indicator_progress));
        }
        cx.notify();
    }

    fn apply_measured_size(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.pending_measured_size.set(None);
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let changed = match self.measured_size {
            Some((prev_w, prev_h)) => (width - prev_w).abs() > 0.5 || (height - prev_h).abs() > 0.5,
            None => true,
        };
        if changed {
            self.measured_size = Some((width, height));
            self.apply_pending_scroll_restore();
            cx.notify();
        }
    }

    fn apply_pending_scroll_restore(&mut self) {
        if !self.collection_tab.is_radio()
            && (self.reload_in_flight || (!self.filter_text.is_empty() && self.filter_in_flight)) {
            return;
        }
        #[cfg(feature = "online_sources")]
        if !self.collection_tab.is_radio() && !self.saved_ready && !self.saved_failed { return; }
        let (Some(saved_y), Some((page_w, page_h))) = (self.restore_scroll, self.measured_size)
        else {
            return;
        };
        let metrics = layout::compute_my_lists_grid_layout(page_w, page_h);
        let item_count = if self.collection_tab.is_radio() {
            #[cfg(feature = "online_sources")]
            { self.filtered_radio_entries().len() }
            #[cfg(not(feature = "online_sources"))]
            { 0 }
        } else {
            #[cfg(feature = "online_sources")]
            { self.collection_grid().order.len() }
            #[cfg(not(feature = "online_sources"))]
            { self.filtered_entries().len() }
        };
        let clamped = layout::clamp_navigation_scroll(saved_y, item_count, &metrics);
        self.scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(-clamped)));
        self.restore_scroll = None;
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if self.reload_in_flight {
            self.reload_queued = true;
            return;
        }
        self.reload_in_flight = true;
        self.reload_generation = self.reload_generation.wrapping_add(1);
        let generation = self.reload_generation;
        let pool = cx.global::<Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let loaded = meliora_core::RUNTIME
                .spawn(load_playlist_entries(pool))
                .await;

            let _ = this.update(cx, |this, cx| {
                this.reload_in_flight = false;
                if this.reload_generation != generation {
                    return;
                }

                match loaded {
                    Ok(Ok(entries)) => {
                        this.entries = Arc::new(entries);
                        this.filtered_cache = None;
                        #[cfg(feature = "online_sources")]
                        { this.collection_grid_cache = None; }
                        this.track_matches.clear();
                        this.load_failed = false;
                        this.filter_generation = this.filter_generation.wrapping_add(1);
                        this.schedule_track_filter(cx);
                        this.apply_pending_scroll_restore();
                    }
                    Ok(Err(err)) => {
                        tracing::warn!(error = %err, "my lists: playlist reload failed");
                        this.load_failed = true;
                    }
                    Err(err) => {
                        tracing::warn!(error = ?err, "my lists: playlist reload task failed");
                        this.load_failed = true;
                    }
                }
                cx.notify();

                if this.reload_queued {
                    this.reload_queued = false;
                    this.reload(cx);
                }
            });
        })
        .detach();
    }

    fn filtered_entries(&mut self) -> Arc<Vec<MyListEntry>> {
        if self.filter_text.is_empty() {
            return self.entries.clone();
        }
        if let Some(entries) = &self.filtered_cache {
            return entries.clone();
        }
        let entries: Arc<Vec<MyListEntry>> = Arc::new(
            self.entries
                .iter()
                .filter(|entry| {
                    let title = playlist_display_title(&entry.playlist);
                    let subtitle = format_playlist_subtitle(entry.playlist.track_count,entry.saved_local,self.local_zh);
                    self.track_matches.contains(&entry.playlist.id)
                        || layout::matches_playlist_filter(
                            title.as_ref(),
                            entry.playlist.name.0.as_ref(),
                            subtitle.as_ref(),
                            &self.filter_text,
                        )
                })
                .cloned()
                .collect(),
        );
        self.filtered_cache = Some(entries.clone());
        entries
    }

    #[cfg(feature = "online_sources")]
    fn collection_grid(&mut self) -> Arc<CollectionGrid> {
        if let Some(cache) = &self.collection_grid_cache { return cache.clone(); }
        let local = self.filtered_entries();
        let query = self.filter_text.trim().to_lowercase();
        let saved = if query.is_empty() { self.saved_rows.clone() } else {
            Arc::new(self.saved_rows.iter().filter(|row| {
                format!("{} {}", row.item.title, saved_subtitle(self.radio_zh))
                    .to_lowercase().contains(&query)
            }).cloned().collect())
        };
        let mut order: Vec<_> = (0..local.len()).map(CollectionIndex::Local)
            .chain((0..saved.len()).map(CollectionIndex::Saved)).collect();
        order.sort_by_key(|index| match *index {
            CollectionIndex::Local(i) => (local[i].playlist.position, 0, local[i].playlist.id),
            CollectionIndex::Saved(i) => (saved[i].position, 1, saved[i].id),
        });
        let grid = Arc::new(CollectionGrid { local, saved, order });
        self.collection_grid_cache = Some(grid.clone());
        grid
    }
    #[cfg(feature = "online_sources")]
    fn filtered_radio_entries(&mut self) -> Arc<Vec<RadioFavorite>> {
        if self.filter_text.is_empty() { return self.radio_entries.clone(); }
        if let Some(rows) = &self.radio_filtered_cache { return rows.clone(); }
        let rows: Arc<Vec<RadioFavorite>> = Arc::new(self.radio_entries.iter()
            .filter(|row| radio_matches(row, &self.filter_text, self.radio_zh))
            .cloned().collect());
        self.radio_filtered_cache = Some(rows.clone());
        rows
    }

    fn is_system_playlist_id(&self, playlist_id: i64) -> bool {
        // Unknown/stale IDs are not eligible for destructive actions.
        !self.entries.iter().any(|entry| {
            entry.playlist.id == playlist_id && entry.playlist.playlist_type == PlaylistType::User
        })
    }

    fn open_create_popup(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "online_sources")]
        { self.popup_serial = self.popup_serial.wrapping_add(1); self.name_saving = false; }
        self.name_input.update(cx, |input, cx| input.reset(cx));
        self.name_popup = Some(NamePopupState {
            renaming_playlist_id: None,
            #[cfg(feature = "online_sources")]
            renaming_saved_id: None,
            pending_focus: true,
            pending_select_all: false,
        });
        cx.notify();
    }

    fn open_rename_popup(&mut self, playlist: &Playlist, cx: &mut Context<Self>) {
        if !layout::playlist_menu_capabilities(playlist.playlist_type == PlaylistType::System)
            .can_rename
        {
            return;
        }
        #[cfg(feature = "online_sources")]
        { self.popup_serial = self.popup_serial.wrapping_add(1); self.name_saving = false; }
        let current_name = playlist.name.0.clone();
        self.name_input.update(cx, |input, cx| {
            input.set_value(cx, current_name);
        });
        self.name_popup = Some(NamePopupState {
            renaming_playlist_id: Some(playlist.id),
            #[cfg(feature = "online_sources")]
            renaming_saved_id: None,
            pending_focus: true,
            pending_select_all: true,
        });
        cx.notify();
    }

    #[cfg(feature = "online_sources")]
    fn open_rename_saved(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.saved_host.read(cx).can_mutate() { return; }
        let Some(reference) = self.saved_rows.iter().find(|r| r.id == id) else { return; };
        let name: SharedString = reference.item.title.clone().into();
        self.name_input.update(cx, |input, cx| input.set_value(cx, name));
        self.popup_serial = self.popup_serial.wrapping_add(1);
        self.name_saving = false;
        self.name_popup = Some(NamePopupState {
            renaming_playlist_id: None, renaming_saved_id: Some(id),
            pending_focus: true, pending_select_all: true,
        });
        cx.notify();
    }
    fn close_name_popup(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "online_sources")]
        { self.popup_serial = self.popup_serial.wrapping_add(1); self.name_saving = false; }
        if self.name_popup.take().is_some() {
            let focus = self.name_input.read(cx).focus_handle();
            self.name_input.update(cx, |input, cx| input.reset(cx));
            // The textbox entity remains alive after the sheet leaves the
            // dispatch tree. Release its stale focus so window-level keyboard
            // actions work again, but never steal focus from a new popup.
            let owner = cx.entity().downgrade();
            let page = self.page_focus.clone();
            cx.defer(move |cx| {
                if !owner.upgrade().is_some_and(|view| {
                    let view = view.read(cx);
                    view.name_popup.is_none()
                        && view.navigation.read(cx).current() == ViewSwitchMessage::MyLists
                }) {
                    return;
                }
                if let Some(main) = crate::ui::app::find_main_window(cx) {
                    let _ = main.update(cx, |_, window, cx| {
                        if focus.is_focused(window) || window.focused(cx).is_none() {
                            page.focus(window, cx);
                        }
                    });
                }
            });
            cx.notify();
        }
    }

    fn submit_name_popup(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.name_popup else {
            return;
        };
        let raw_value = self.name_input.read(cx).value(cx);
        let name = match layout::validate_playlist_name(raw_value.as_ref()) {
            layout::PlaylistNameValidation::Valid(trimmed) => trimmed,
            layout::PlaylistNameValidation::Empty => {
                // Keep popup open on empty/whitespace input, matching
                // MyListsPage.qml:145 (`enabled: nameField.text.trim().length > 0`).
                return;
            }
        };

        #[cfg(feature = "online_sources")]
        if let Some(id) = popup.renaming_saved_id {
            if self.name_saving { return; }
            let serial = self.popup_serial;
            let weak = cx.weak_entity();
            let done = Box::new(move |ok, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    if this.popup_serial != serial { return; }
                    this.name_saving = false;
                    if ok { this.close_name_popup(cx); } else { cx.notify(); }
                });
            });
            self.name_saving = self.saved_host.update(cx, |host, cx| host.rename(id, name, done, cx));
            cx.notify();
            return;
        }
        match popup.renaming_playlist_id {
            Some(pl_id) => {
                if self.is_system_playlist_id(pl_id) {
                    self.close_name_popup(cx);
                    return;
                }
                match cx.rename_playlist(pl_id, &name) {
                    Ok(()) => {
                        let tracker = cx.global::<Models>().playlist_tracker.clone();
                        announce_playlist_update(&tracker, cx, pl_id);
                        self.close_name_popup(cx);
                    }
                    Err(err) => {
                        if is_duplicate_playlist_name(&err) {
                            emit_toast(playlist_name_taken_toast(&name));
                        } else {
                            error!("Failed to rename playlist {}: {}", pl_id, err);
                        }
                    }
                }
            }
            None => match cx.create_playlist(&name) {
                Ok(id) => {
                    let tracker = cx.global::<Models>().playlist_tracker.clone();
                    announce_playlist_update(&tracker, cx, id);
                    self.close_name_popup(cx);
                }
                Err(err) => {
                    if is_duplicate_playlist_name(&err) {
                        emit_toast(playlist_name_taken_toast(&name));
                    } else {
                        error!("Failed to create playlist '{}': {}", name, err);
                    }
                }
            },
        }
        cx.notify();
    }

    fn clear_pending_delete_playlist(&mut self, cx: &mut Context<Self>) {
        if self.pending_delete_playlist.take().is_some() {
            cx.notify();
        }
    }

    fn delete_playlist(&mut self, pl_id: i64, cx: &mut Context<Self>) {
        if self.is_system_playlist_id(pl_id) {
            return;
        }
        if let Err(err) = cx.delete_playlist(pl_id) {
            error!("Failed to delete playlist {}: {}", pl_id, err);
            return;
        }

        self.pending_delete_playlist = None;

        let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();
        playlist_tracker.update(cx, |_, cx| cx.emit(PlaylistEvent::PlaylistDeleted(pl_id)));

        let playlist_sort_methods = cx.global::<Models>().playlist_sort_methods.clone();
        playlist_sort_methods.update(cx, |map, _| {
            map.remove(&pl_id);
        });

        let switcher_model = cx.global::<Models>().switcher_model.clone();
        switcher_model.update(cx, |history, cx| {
            let was_current = history.current() == ViewSwitchMessage::Playlist(pl_id);
            history.retain(|v| *v != ViewSwitchMessage::Playlist(pl_id));
            if was_current {
                cx.emit(ViewSwitchMessage::Refresh);
            }
            cx.notify();
        });
    }

    fn navigate_to_playlist(
        navigation: &Entity<NavigationHistory>,
        playlist_id: i64,
        cx: &mut App,
    ) {
        let navigation = navigation.clone();
        cx.defer(move |cx| {
            navigation.update(cx, |_, cx| {
                cx.emit(ViewSwitchMessage::Playlist(playlist_id));
            });
        });
    }

    fn advance_tab_indicator(&mut self, window: &mut Window, cx: &App) {
        let reduced = reduced_motion_enabled(cx);
        if reduced {
            self.tab_indicator_progress = self.tab_indicator_target;
            self.tab_indicator_transition = None;
            return;
        }
        let Some((start, from)) = self.tab_indicator_transition else {
            return;
        };
        let elapsed_ms = start.elapsed().as_secs_f32() * 1000.0;
        let (progress, done) = layout::interpolate_tab_indicator(
            from,
            self.tab_indicator_target,
            elapsed_ms,
            layout::TAB_SLIDE_DURATION_MS,
            false,
        );
        self.tab_indicator_progress = progress;
        if done {
            self.tab_indicator_transition = None;
        } else {
            window.request_animation_frame();
        }
    }

    /// One QML ArtworkTile geometry, typography and motion implementation for
    /// both local playlist and online radio-favorite cards. The host provides
    /// typed data/identity and real actions; rendering never looks up the DB.
    fn artwork_tile(
        motion_id: ElementId,
        tile_id: ElementId,
        image_id: ElementId,
        title: SharedString,
        subtitle: SharedString,
        artwork: Option<ManagedImageKey>,
        metrics: layout::MyListsGridLayout,
        theme: &Theme,
        on_activate: impl Fn(&mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let title_color = theme.text;
        let subtitle_color = theme.text_secondary;

        let motion = window.use_keyed_state(motion_id, cx, |_, _| {
            TileMotion::default()
        });
        let reduced = reduced_motion_enabled(cx);
        let mut animating = false;
        motion.update(cx, |state, _| {
            let elapsed_ms = state
                .transition
                .map(|(start, _)| start.elapsed().as_secs_f32() * 1000.0)
                .unwrap_or(0.0);
            animating = state.advance(elapsed_ms, reduced);
        });
        if animating {
            window.request_animation_frame();
        }

        let scale = motion.read(cx).scale;
        let side = metrics.tile_size * scale;
        let radius = grid_geo::tile_corner_radius(metrics.tile_size, false) * scale;
        let glyph_size = grid_geo::placeholder_glyph_size(metrics.tile_size) * scale;
        // Derive decode hints from unscaled tile_size so hover/press animations
        // never change the ManagedImage cache key or trigger re-decoding.
        let thumb_pixels =
            grid_geo::artwork_pixels_for_tile(metrics.tile_size, window.scale_factor());

        let cover_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let cover_probe = cover_bounds.clone();
        let morph_artwork = artwork.clone();
        let image = div()
            .size(px(side))
            .rounded(px(radius))
            .overflow_hidden()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset(px(1.0))
                    .rounded(px((radius - 1.0).max(0.0)))
                    .bg(rgb(0x8597a5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(LISTENFREE_MUSIC)
                            .size(px(glyph_size))
                            .text_color(rgba(0xffffffe0)),
                    ),
            )
            .when_some(artwork, |this, key| {
                this.child(
                    div().absolute().top_0().left_0().size(px(side)).child(
                        managed_image(image_id, key)
                            .size(px(side))
                            .rounded(px(radius))
                            .thumb_max(thumb_pixels)
                            .object_fit(ObjectFit::Cover),
                    ),
                )
            })
            .child(
                canvas(|_, _, _| (), move |bounds, _, _, _| {
                    cover_probe.set(Some(bounds));
                })
                .absolute()
                .inset_0(),
            );

        let hover = motion.clone();
        let down = motion.clone();
        let up = motion.clone();
        let up_out = motion;

        // Keep the hitbox fixed at tile_size × (tile_size + 43) while scaling the
        // visual subtree around its center so hover never oscillates on edges.
        div()
            .id(tile_id)
            .relative()
            .w(px(metrics.tile_size))
            .h(px(metrics.tile_height))
            .cursor_pointer()
            .on_hover(move |yes, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                hover.update(cx, |state, cx| {
                    if state.pointer.hovered != *yes {
                        state.pointer.hovered = *yes;
                        if !*yes {
                            state.pointer.pressed = false;
                        }
                        state.retarget(reduced);
                        cx.notify();
                    }
                });
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                down.update(cx, |state, cx| {
                    if !state.pointer.pressed {
                        state.pointer.pressed = true;
                        state.retarget(reduced);
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                up.update(cx, |state, cx| {
                    if state.pointer.pressed {
                        state.pointer.pressed = false;
                        state.retarget(reduced);
                        cx.notify();
                    }
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                up_out.update(cx, |state, cx| {
                    if state.pointer.pressed {
                        state.pointer.pressed = false;
                        state.retarget(reduced);
                        cx.notify();
                    }
                });
            })
            .on_click(move |_, _, cx| {
                super::collection_morph::arm_grid_cover_morph(
                    cover_bounds.get(),
                    radius,
                    morph_artwork.clone(),
                    cx,
                );
                on_activate(cx);
            })
            .child(
                div()
                    .absolute()
                    .left(px((metrics.tile_size - side) / 2.0))
                    .top(px(metrics.tile_height * (1.0 - scale) / 2.0))
                    .w(px(side))
                    .h(px(metrics.tile_height * scale))
                    .child(image)
                    .child(
                        div()
                            .absolute()
                            .top(px(layout::tile_title_y(metrics.tile_size) * scale))
                            .w_full()
                            .text_size(px(grid_geo::TILE_TITLE_FONT_SIZE * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .text_center()
                            .text_color(title_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(layout::tile_subtitle_y(metrics.tile_size) * scale))
                            .w_full()
                            .text_size(px(grid_geo::TILE_SUBTITLE_FONT_SIZE * scale))
                            .text_center()
                            .text_color(subtitle_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(subtitle),
                    ),
            )
    }

    /// Closing a menu must not leave keyboard dispatch attached to a removed
    /// virtual-grid tile. Preserve any focus the user has moved to meanwhile.
    fn return_from_tile_menu(view: WeakEntity<Self>, window: &mut Window, cx: &mut App) {
        let previous = window.focused(cx);
        window.defer(cx,move |window,cx| {
            let Some(view)=view.upgrade() else {return};
            let model=view.read(cx);
            if model.name_popup.is_some() || model.navigation.read(cx).current()!=ViewSwitchMessage::MyLists {return;}
            let current=window.focused(cx);
            if current.is_none() || current == previous {
                model.page_focus.clone().focus(window,cx);
            }
        });
    }

    fn render_tile(
        entry: &MyListEntry,
        metrics: layout::MyListsGridLayout,
        navigation: &Entity<NavigationHistory>,
        view_weak: &WeakEntity<Self>,
        pending_delete_playlist: Option<i64>,
        theme: &Theme,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let playlist = &entry.playlist;
        let pl_id = playlist.id;
        let tile_key = pl_id as u64;
        let is_system = playlist.playlist_type == PlaylistType::System;
        let caps = layout::playlist_menu_capabilities(is_system);
        let title = playlist_display_title(playlist);
        let lang=&cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
        let subtitle = format_playlist_subtitle(playlist.track_count,entry.saved_local,lang.is_empty()||lang.starts_with("zh"));
        let artwork = entry.cover_source.map(|source| match source {
            PlaylistCoverSource::Album(id) => ManagedImageKey::Album(id),
            PlaylistCoverSource::Track(id) => ManagedImageKey::Track(id),
        });
        #[cfg(feature="online_sources")]
        let artwork=artwork.or_else(||entry.catalog_cover.as_deref()
            .and_then(meliora_core::online_sources::catalog_search::catalog_cover_url)
            .map(|url|ManagedImageKey::CatalogCover(url.to_string().into())));
        let nav_click = navigation.clone();
        let tile = Self::artwork_tile(
            ("my-list-motion", tile_key).into(),
            ("my-list-tile", tile_key).into(),
            ("my-list-art", tile_key).into(),
            title, subtitle, artwork, metrics, theme,
            move |cx| Self::navigate_to_playlist(&nav_click, pl_id, cx),
            window, cx,
        );

        let nav_menu = navigation.clone();
        let weak_close = view_weak.clone();
        let weak_rename = view_weak.clone();
        let weak_delete = view_weak.clone();
        let playlist_for_rename = playlist.clone();
        let playlist_name_for_export: String = playlist.name.0.to_string();
        let pending_confirm = pending_delete_playlist == Some(pl_id);

        let wrapped = context(("my-list-context", tile_key))
            .with(tile)
            .on_close(move |window, cx| {
                if let Some(entity) = weak_close.upgrade() {
                    entity.update(cx, |this, cx| {
                        this.clear_pending_delete_playlist(cx);
                    });
                }
                Self::return_from_tile_menu(weak_close.clone(),window,cx);
            })
            .menu_on_open(move |_, cx| {
                // Context owns base-theme optical backdrop and foreground.
                let theme = cx.global::<Theme>();
                let status_error = theme.status_error;
                let nav_open = nav_menu.clone();
                let weak_rename = weak_rename.clone();
                let weak_delete = weak_delete.clone();
                let playlist_for_rename = playlist_for_rename.clone();
                let export_name = playlist_name_for_export.clone();

                div()
                    .child(
                        menu()
                            .text_color(theme.text)
                            .min_w(px(layout::CONTEXT_MENU_WIDTH))
                            .p(px(layout::CONTEXT_MENU_PADDING))
                            .when(caps.can_open, |m| {
                                m.item(menu_item(
                                    ("my-list-open", tile_key),
                                    None::<&'static str>,
                                    tr!("MY_LISTS_OPEN_PLAYLIST", "Open playlist"),
                                    move |_, _, cx| {
                                        Self::navigate_to_playlist(&nav_open, pl_id, cx);
                                    },
                                ))
                            })
                            .item(menu_item(
                                ("my-list-export", tile_key),
                                Some(FILE_EXPORT),
                                tr!("EXPORT_PLAYLIST"),
                                move |_, _, cx| {
                                    let _ = export_playlist(cx, pl_id, &export_name);
                                },
                            ))
                            .when(caps.can_rename || caps.can_remove, |m| {
                                m.item(menu_separator())
                            })
                            .when(caps.can_rename, |m| {
                                m.item(menu_item(
                                    ("my-list-rename", tile_key),
                                    Some(PENCIL),
                                    tr!("RENAME_PLAYLIST"),
                                    move |_, _, cx| {
                                        if let Some(entity) = weak_rename.upgrade() {
                                            let playlist = playlist_for_rename.clone();
                                            entity.update(cx, move |this, cx| {
                                                this.open_rename_popup(&playlist, cx);
                                            });
                                        }
                                    },
                                ))
                            })
                            .when(caps.can_remove, |m| {
                                if pending_confirm {
                                    m.item(
                                        menu_item(
                                            ("my-list-remove-confirm", tile_key),
                                            Some(CROSS),
                                            tr!("DELETE_PLAYLIST_CONFIRM"),
                                            move |_, _, cx| {
                                                if let Some(entity) = weak_delete.upgrade() {
                                                    entity.update(cx, |this, cx| {
                                                        this.delete_playlist(pl_id, cx);
                                                    });
                                                }
                                            },
                                        )
                                        .text_color(status_error)
                                        .icon_color(status_error),
                                    )
                                } else {
                                    m.item(menu_item(
                                        ("my-list-remove", tile_key),
                                        Some(CROSS),
                                        tr!("MY_LISTS_REMOVE_PLAYLIST", "Remove from My Favorites"),
                                        move |_, _, cx| {
                                            if let Some(entity) = weak_delete.upgrade() {
                                                entity.update(cx, |this, cx| {
                                                    this.pending_delete_playlist = Some(pl_id);
                                                    cx.notify();
                                                });
                                            }
                                            cx.stop_propagation();
                                        },
                                    ))
                                }
                            }),
                    )
                    .into_any_element()
            });

        div()
            .w_full()
            .h_full()
            .flex()
            .justify_center()
            .child(wrapped)
            .into_any_element()
    }

    #[cfg(feature = "online_sources")]
    fn render_radio_tile(
        row: &RadioFavorite,
        view: &WeakEntity<Self>,
        metrics: layout::MyListsGridLayout,
        theme: &Theme,
        zh: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        use super::radio_host;
        use meliora_core::online_sources::catalog_search::catalog_cover_url;
        let key = radio_host::saved_key(row);
        let identity = row.identity.clone();
        let on_click = identity.clone();
        let open_id = identity.clone();
        let remove_id = identity;
        let podcast = row.identity.kind == RadioKind::Podcast;
        let artwork = row.artwork.as_ref().filter(|url| catalog_cover_url(url).is_some())
            .map(|url| ManagedImageKey::CatalogCover(url.clone().into()));
        let title: SharedString = row.title.clone().into();
        let subtitle = radio_subtitle(row, zh);
        let tile = Self::artwork_tile(
            format!("my-radio-favorite-motion:{key}").into(),
            format!("my-radio-favorite-card:{key}").into(),
            format!("my-radio-favorite-art:{key}").into(),
            title, subtitle, artwork, metrics, theme,
            move |cx| radio_host::activate_saved(on_click.clone(), cx),
            window, cx,
        );
        let open_key: ElementId = format!("my-radio-favorite-open:{key}").into();
        let remove_key: ElementId = format!("my-radio-favorite-remove:{key}").into();
        let return_focus = view.clone();
        let wrapped = context(format!("my-radio-favorite-context:{key}"))
            .with(tile)
            .on_close(move |window,cx| Self::return_from_tile_menu(return_focus.clone(),window,cx))
            .menu_on_open(move |_, _| {
                let open_id = open_id.clone();
                let remove_id = remove_id.clone();
                menu()
                    .min_w(px(layout::CONTEXT_MENU_WIDTH))
                    .p(px(layout::CONTEXT_MENU_PADDING))
                    .item(menu_item(
                        open_key.clone(),
                        None::<&'static str>,
                        match (podcast, zh) {
                            (true,true) => "打开播客", (true,false) => "Open podcast",
                            (false,true) => "立即播放", (false,false) => "Play now",
                        },
                        move |_,_,cx| radio_host::activate_saved(open_id.clone(), cx),
                    ).disabled(!podcast))
                    .item(menu_item(
                        remove_key.clone(), Some(CROSS), if zh { "取消收藏" } else { "Remove favorite" },
                        move |_,_,cx| radio_host::remove_saved(remove_id.clone(), cx),
                    ))
                    .into_any_element()
            });
        div().w_full().h_full().flex().justify_center().child(wrapped).into_any_element()
    }

    #[cfg(feature = "online_sources")]
    fn render_saved_tile(
        reference: &SavedReference,
        metrics: layout::MyListsGridLayout,
        view: &WeakEntity<Self>,
        theme: &Theme,
        zh: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = reference.id;
        let key = reference.key();
        let click = key.clone();
        let open = key.clone();
        let refresh = key.clone();
        let remove = key.clone();
        let rename = view.clone();
        let return_focus = view.clone();
        let artwork = reference.item.artwork.as_ref()
            .map(|url| ManagedImageKey::CatalogCover(url.clone().into()));
        let tile = Self::artwork_tile(
            ("saved-catalog-motion", id as u64).into(), ("saved-catalog-card", id as u64).into(),
            ("saved-catalog-art", id as u64).into(), reference.item.title.clone().into(),
            saved_subtitle(zh).into(), artwork, metrics, theme,
            move |cx| crate::ui::search::online_catalog::open_saved_collection(click.clone(), cx),
            window, cx,
        );
        let wrapped = context(("saved-catalog-context", id as u64))
            .with(tile)
            .on_close(move |window,cx| Self::return_from_tile_menu(return_focus.clone(),window,cx))
            .menu_on_open(move |_, cx| {
                let busy = !saved_catalog::host(cx).read(cx).can_mutate();
                let open = open.clone();
                let refresh = refresh.clone();
                let remove = remove.clone();
                let rename = rename.clone();
                menu().min_w(px(layout::CONTEXT_MENU_WIDTH)).p(px(layout::CONTEXT_MENU_PADDING))
                    .item(menu_item(("saved-catalog-open", id as u64), None::<&'static str>,
                        if zh { "进入歌单" } else { "Open collection" },
                        move |_,_,cx| crate::ui::search::online_catalog::open_saved_collection(open.clone(), cx)))
                    .item(menu_item(("saved-catalog-refresh", id as u64), Some(LISTENFREE_REPEAT),
                        if zh { "更新网络歌单" } else { "Refresh online collection" },
                        move |_,_,cx| { saved_catalog::host(cx).update(cx, |host,cx| { host.refresh_reference(refresh.clone(),cx); }); })
                        .disabled(busy))
                    .item(menu_item(("saved-catalog-rename", id as u64), Some(PENCIL),
                        if zh { "重命名" } else { "Rename" },
                        move |_,_,cx| { let _=rename.update(cx, |view,cx| view.open_rename_saved(id,cx)); })
                        .disabled(busy))
                    .item(menu_item(("saved-catalog-remove", id as u64), Some(CROSS),
                        if zh { "从我的收藏移除" } else { "Remove from My Favorites" },
                        move |_,_,cx| { saved_catalog::host(cx).update(cx, |host,cx| { host.remove(remove.clone(),cx); }); })
                        .disabled(busy))
                    .into_any_element()
            });
        div().w_full().h_full().flex().justify_center().child(wrapped).into_any_element()
    }
    fn render_catalog_refresh(&self, theme:&Theme, cx:&mut Context<Self>)->AnyElement {
        #[cfg(feature = "online_sources")]
        let enabled = !self.online_directory.read(cx).busy();
        #[cfg(not(feature = "online_sources"))]
        let enabled = false;
        #[cfg(feature = "online_sources")]
        let label: SharedString = if self.radio_zh { "刷新网络歌单" } else { "Refresh online playlists" }.into();
        #[cfg(not(feature = "online_sources"))]
        let label: SharedString = tr!("MY_LISTS_REFRESH_UNAVAILABLE","Online playlist refresh is not yet available").into();
        div().id("my-lists-refresh")
            .size(px(layout::REFRESH_BUTTON_DIAMETER)).rounded(px(layout::REFRESH_BUTTON_DIAMETER / 2.0))
            .flex().items_center().justify_center().tooltip(build_tooltip(label))
            .when(!enabled,|d|d.opacity(layout::REFRESH_BUTTON_DISABLED_OPACITY))
            .when(enabled,|d| {
                #[cfg(feature = "online_sources")]
                let d=d.cursor_pointer().hover(|s|s.bg(rgba(0x80808028)))
                    .on_click(cx.listener(|this,_,_,cx| {
                        this.saved_host.update(cx,|host,cx|host.retry_read(cx));
                        this.online_directory.update(cx,|host,cx|host.refresh_from_favorites(cx));
                    }));
                d
            })
            .child(icon(LISTENFREE_REPEAT).size(px(layout::refresh_button_glyph_size())).text_color(theme.text)).into_any_element()
    }

    fn render_segmented_tabs(
        &self,
        is_dark: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use meliora_ui_core::glass::{self, Material};

        let glass_bg = glass::pill_tint(is_dark, false);
        let glass_border = glass::rim_border(is_dark);
        let pill_bg = if is_dark {
            rgba(0xffffff_36)
        } else {
            rgba(0xffffff_c6)
        };
        let pill_border = if is_dark {
            rgba(0xffffff_54)
        } else {
            rgba(0xffffff_cc)
        };
        let hover_bg = glass::pill_hover_tint(is_dark, false);
        let pill_x = layout::tab_indicator_x(self.tab_indicator_progress);
        let active_tab = self.collection_tab;

        let text_color = theme.text;
        let inactive_color = theme.text_secondary;
        let mut tab_items = Vec::with_capacity(2);
        for (tab, id, label) in [
            (
                CollectionTab::Playlists,
                "my-lists-tab-playlists",
                SharedString::from(tr!("MY_LISTS_TAB_PLAYLISTS", "Playlists")),
            ),
            (
                CollectionTab::Radio,
                "my-lists-tab-radio",
                SharedString::from(tr!("MY_LISTS_TAB_RADIO", "Radio")),
            ),
        ] {
            let selected = active_tab == tab;
            tab_items.push(
                div()
                    .id(id)
                    .w(px(layout::TAB_CELL_WIDTH))
                    .h(px(layout::TAB_CELL_HEIGHT))
                    .rounded(px(layout::TAB_CELL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(!selected, |this| {
                        this.hover(move |s| s.bg(hover_bg).text_color(text_color))
                    })
                    .text_size(px(layout::TAB_FONT_SIZE))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if selected { text_color } else { inactive_color })
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_collection_tab(tab, cx);
                    }))
                    .child(label),
            );
        }

        // Do not chain `.relative()` after `.absolute()` in GPUI (it overwrites Position).
        div()
            .absolute()
            .left(px(layout::TAB_BAR_X))
            .top(px(layout::TAB_BAR_Y))
            .w(px(layout::TAB_BAR_WIDTH))
            .h(px(layout::TAB_BAR_HEIGHT))
            .rounded(px(layout::TAB_BAR_RADIUS))
            .backdrop_filter(Material::GlassPill.filters())
            .shadow(vec![glass::pill_shadow(is_dark)])
            .bg(glass_bg)
            .border_1()
            .border_color(glass_border)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(pill_x))
                    .top(px(layout::TAB_OUTER_PADDING))
                    .w(px(layout::TAB_CELL_WIDTH))
                    .h(px(layout::TAB_CELL_HEIGHT))
                    .rounded(px(layout::TAB_CELL_RADIUS))
                    .bg(pill_bg)
                    .border_1()
                    .border_color(pill_border)
                    .shadow(vec![glass::pill_shadow(is_dark)]),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout::TAB_OUTER_PADDING))
                    .top(px(layout::TAB_OUTER_PADDING))
                    .flex()
                    .items_center()
                    .children(tab_items),
            )
            .into_any_element()
    }

    fn render_name_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use meliora_ui_core::glass;

        let Some(popup) = self.name_popup.as_mut() else {
            return div().into_any_element();
        };
        let is_renaming = popup.renaming_playlist_id.is_some();
        #[cfg(feature = "online_sources")]
        let is_renaming = is_renaming || popup.renaming_saved_id.is_some();
        let should_focus = popup.pending_focus;
        let should_select_all = popup.pending_select_all;
        popup.pending_focus = false;
        popup.pending_select_all = false;

        if should_select_all {
            self.name_input.update(cx, |input, cx| {
                input.select_all(cx);
            });
        }
        let focus_handle = self.name_input.read(cx).focus_handle();
        if should_focus {
            focus_handle.focus(window, cx);
        }
        let input_focused = focus_handle.is_focused(window);
        let input_model = self.name_input.read(cx).input_model();

        // The modal sheet is an independent base-theme surface, not the
        // bright/dark palette projected onto the surrounding music canvas.
        let sheet_theme = cx.global::<Theme>().clone();
        let dark = {
            let bg = sheet_theme.background_primary;
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        };
        let popup_title: SharedString = if is_renaming {
            tr!("RENAME_PLAYLIST").into()
        } else {
            tr!("MY_LISTS_CREATE_TITLE", "New Playlist").into()
        };
        let valid_name = !self.name_input.read(cx).value(cx).trim().is_empty();
        #[cfg(feature = "online_sources")]
        let valid_name = valid_name && !self.name_saving;
        let weak_exit = cx.entity().downgrade();

        let divider = if dark {
            rgba(0xffffff_1a)
        } else {
            rgba(0x000000_12)
        };
        let pill_bg = glass::pill_tint(dark, false);
        let pill_hover = glass::pill_hover_tint(dark, false);
        let pill_active = glass::pill_tint(dark, true);
        let pill_border = glass::rim_border(dark);
        let input_bg = if dark {
            rgba(0x161c24_68)
        } else {
            rgba(0xffffff_92)
        };
        let input_border = if input_focused {
            sheet_theme.button_primary_border
        } else {
            pill_border
        };
        let primary_bg = sheet_theme
            .button_primary
            .opacity(if dark { 0.80 } else { 0.90 });
        let primary_hover = sheet_theme
            .button_primary_hover
            .opacity(if dark { 0.90 } else { 0.96 });
        let primary_active = sheet_theme.button_primary_active;
        let primary_border = if dark {
            rgba(0xffffff_48)
        } else {
            rgba(0xffffff_9e)
        };

        modal()
            .on_exit(move |_, cx| {
                if let Some(entity) = weak_exit.upgrade() {
                    entity.update(cx, |this, cx| this.close_name_popup(cx));
                }
            })
            .child(
                div()
                    .w(px(380.0))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(22.0))
                            .pt(px(20.0))
                            .pb(px(14.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(17.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(sheet_theme.text)
                                    .child(popup_title),
                            )
                            .child(
                                div()
                                    .id("my-lists-name-close")
                                    .size(px(26.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(pill_bg)
                                    .border_1()
                                    .border_color(pill_border)
                                    .hover(move |s| s.bg(pill_hover))
                                    .active(move |s| s.bg(pill_active))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_name_popup(cx);
                                    }))
                                    .child(
                                        icon(CROSS)
                                            .size(px(12.0))
                                            .text_color(sheet_theme.text_secondary),
                                    ),
                            ),
                    )
                    .child(
                        div().px(px(22.0)).pb(px(18.0)).child(
                            div()
                                .id("my-lists-name-field")
                                .track_focus(&focus_handle)
                                .w_full()
                                .h(px(38.0))
                                .px(px(12.0))
                                .rounded(px(12.0))
                                .bg(input_bg)
                                .border_1()
                                .border_color(input_border)
                                .shadow(vec![glass::pill_shadow(dark)])
                                .flex()
                                .items_center()
                                .text_sm()
                                .text_color(sheet_theme.text)
                                .child(div().w_full().child(input_model)),
                        ),
                    )
                    .child(
                        div()
                            .px(px(22.0))
                            .py(px(14.0))
                            .border_t_1()
                            .border_color(divider)
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("my-lists-name-cancel")
                                    .h(px(32.0))
                                    .px(px(16.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(pill_bg)
                                    .border_1()
                                    .border_color(pill_border)
                                    .shadow(vec![glass::pill_shadow(dark)])
                                    .hover(move |s| s.bg(pill_hover))
                                    .active(move |s| s.bg(pill_active))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(sheet_theme.text)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_name_popup(cx);
                                    }))
                                    .child(tr!("CANCEL")),
                            )
                            .child(
                                div()
                                    .id("my-lists-name-save")
                                    .h(px(32.0))
                                    .px(px(18.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(primary_bg)
                                    .border_1()
                                    .border_color(primary_border)
                                    .shadow(vec![glass::pill_shadow(dark)])
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(sheet_theme.button_primary_text)
                                    .when(!valid_name, |b| b.opacity(0.42).cursor_default())
                                    .when(valid_name, |b| {
                                        b.cursor_pointer()
                                            .hover(move |s| s.bg(primary_hover))
                                            .active(move |s| s.bg(primary_active))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.submit_name_popup(cx);
                                            }))
                                    })
                                    .child(tr!("MY_LISTS_SAVE", "Save")),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for MyListsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance_tab_indicator(window, cx);

        let view_weak = cx.entity().downgrade();
        let pending_size = self.pending_measured_size.clone();
        let prev_size = self.measured_size;
        let bounds_probe = div().absolute().inset_0().child(
            canvas(
                |bounds, _, _| {
                    let width: f32 = bounds.size.width.into();
                    let height: f32 = bounds.size.height.into();
                    (width, height)
                },
                move |_, (width, height), _, cx| {
                    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
                        return;
                    }
                    let same_as_prev = prev_size.is_some_and(|(pw, ph)| {
                        (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5
                    });
                    if same_as_prev {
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

        let (page_w, page_h) = self
            .measured_size
            .unwrap_or((layout::FALLBACK_PAGE_WIDTH, layout::FALLBACK_PAGE_HEIGHT));
        let metrics = layout::compute_my_lists_grid_layout(page_w, page_h);

        #[cfg(not(feature = "online_sources"))]
        let visible_entries: Arc<Vec<MyListEntry>> = if self.collection_tab.is_radio() {
            Arc::new(Vec::new())
        } else {
            self.filtered_entries()
        };
        let is_radio = self.collection_tab.is_radio();
        #[cfg(feature = "online_sources")]
        let collection_grid = if is_radio { None } else { Some(self.collection_grid()) };
        #[cfg(feature = "online_sources")]
        let radio_entries = if is_radio { self.filtered_radio_entries() } else { Arc::new(Vec::new()) };
        #[cfg(feature = "online_sources")]
        let radio_zh = self.radio_zh;
        #[cfg(feature = "online_sources")]
        let radio_count = radio_entries.len();
        #[cfg(not(feature = "online_sources"))]
        let radio_count = 0usize;
        #[cfg(feature = "online_sources")]
        let visible_count = if is_radio { radio_count } else { collection_grid.as_ref().map(|g| g.order.len()).unwrap_or(0) };
        #[cfg(not(feature = "online_sources"))]
        let visible_count = if is_radio { radio_count } else { visible_entries.len() };
        #[cfg(feature = "online_sources")]
        let empty_state = if is_radio {
            layout::resolve_radio_empty_state(radio_count, !self.radio_store_ok, &self.filter_text)
        } else {
            layout::resolve_empty_state(self.collection_tab, visible_count, self.load_failed || self.saved_failed, &self.filter_text)
        };
        #[cfg(not(feature = "online_sources"))]
        let empty_state = layout::resolve_empty_state(self.collection_tab, visible_count, self.load_failed, &self.filter_text);

        let theme = meliora_ui_core::canvas_background::theme(cx).clone();
        let is_dark = if meliora_ui_core::canvas_background::active(cx){meliora_ui_core::canvas_background::is_dark_canvas(cx)}else{is_dark_theme(&theme)};
        let count_text: SharedString = if self.collection_tab.is_radio() {
            trn!(
                "MY_LISTS_RADIO_COUNT",
                "{{count}} radio station or podcast",
                "{{count}} radio stations & podcasts",
                count = radio_count
            )
            .into()
        } else {
            trn!(
                "MY_LISTS_COUNT",
                "{{count}} playlist",
                "{{count}} playlists",
                count = visible_count
            )
            .into()
        };

        let loading = self.filter_in_flight || self.reload_in_flight;
        #[cfg(feature = "online_sources")]
        let loading = loading || (!self.saved_ready && !self.saved_failed);
        let empty_label: Option<SharedString> = if !is_radio
            && visible_count == 0
            && loading
        {
            Some(tr!("MY_LISTS_LOADING", "Loading favorites…").into())
        } else {
            empty_state.map(|kind| match kind {
                layout::EmptyStateKind::LoadFailed => {
                    if is_radio {
                        if cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh") {
                            "收藏资料无法读取，已保留原文件".into()
                        } else { "Favorites could not be read; original file preserved".into() }
                    } else { tr!("MY_LISTS_READ_FAILED", "Could not load playlists").into() }
                }
                layout::EmptyStateKind::RadioUnavailable => tr!("MY_LISTS_RADIO_UNAVAILABLE", "Radio and podcasts are not yet available").into(),
                layout::EmptyStateKind::NoRadioFavorites => {
                    if cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh") {
                        "在电台页面点击爱心，收藏喜欢的电台与节目".into()
                    } else { "Tap the heart on the radio page to save stations and programs".into() }
                }
                layout::EmptyStateKind::NoSearchMatch => tr!("MY_LISTS_NO_MATCH", "No matching favorites").into(),
                layout::EmptyStateKind::NoPlaylists => tr!("MY_LISTS_EMPTY_PLAYLISTS", "Create a playlist to save your favorite music").into(),
            })
        };

        let tabs = self.render_segmented_tabs(is_dark, &theme, cx);
        let nav = self.navigation.clone();
        let tile_weak = cx.entity().downgrade();
        let tile_theme = theme.clone();
        let pending_delete = self.pending_delete_playlist;
        let scroll = self.scroll.clone();
        let name_popup = self.render_name_popup(window, cx);

        div()
            .track_focus(&self.page_focus)
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .child(bounds_probe)
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(layout::GRID_Y))
                    .flex_shrink_0()
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::HEADER_TITLE_X))
                            .top(px(layout::HEADER_TITLE_Y))
                            .flex()
                            .flex_col()
                            .gap(px(layout::HEADER_TITLE_SPACING))
                            .child(
                                div()
                                    .text_size(px(layout::HEADER_TITLE_FONT_SIZE))
                                    .line_height(px(30.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(tr!("NAV_MY_FAVORITES")),
                            )
                            .child(
                                div()
                                    .text_size(px(layout::HEADER_COUNT_FONT_SIZE))
                                    .line_height(px(14.0))
                                    .text_color(theme.text_secondary)
                                    .child(count_text),
                            ),
                    )
                    .when(self.collection_tab.shows_playlist_actions(), |this| {
                        this.child(
                            div()
                                .absolute()
                                .right(px(layout::HEADER_ACTIONS_RIGHT))
                                .top(px(layout::HEADER_ACTIONS_Y))
                                .flex()
                                .items_center()
                                .gap(px(layout::HEADER_ACTIONS_GAP))
                                .child(
                                    button()
                                        .id("my-lists-create-playlist")
                                        .min_w(px(layout::CREATE_BUTTON_MIN_WIDTH))
                                        .h(px(layout::CREATE_BUTTON_HEIGHT))
                                        .px(px(layout::CREATE_BUTTON_PADDING_X))
                                        .rounded(px(layout::CREATE_BUTTON_RADIUS))
                                        .gap(px(layout::CREATE_BUTTON_GAP))
                                        .text_size(px(layout::CREATE_BUTTON_FONT_SIZE))
                                        .font_weight(FontWeight::MEDIUM)
                                        // Button's background/hover use the base theme,
                                        // independent of the projected canvas.
                                        .text_color(cx.global::<Theme>().text)
                                        .child(
                                            icon(PLUS)
                                                .size(px(layout::CREATE_BUTTON_ICON_SIZE))
                                                .text_color(cx.global::<Theme>().text),
                                        )
                                        .child(tr!("MY_LISTS_CREATE_BUTTON", "New Playlist"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_create_popup(cx);
                                        })),
                                )
                                .child(
                                    self.render_catalog_refresh(&theme,cx)
                                ),
                        )
                    })
                    .child(tabs),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(
                        div().w_full().h_full().px(px(layout::GRID_X)).child(
                            uniform_grid(
                                "listenfree-my-lists-grid",
                                visible_count,
                                Some(scroll),
                                move |idx, window, cx| {
                                    #[cfg(feature = "online_sources")]
                                    if is_radio {
                                        return Self::render_radio_tile(&radio_entries[idx], &tile_weak, metrics, &tile_theme, radio_zh, window, cx);
                                    }
                                    #[cfg(feature = "online_sources")]
                                    let entry = {
                                        let grid = collection_grid.as_ref().expect("playlist grid");
                                        match grid.order[idx] {
                                            CollectionIndex::Local(i) => &grid.local[i],
                                            CollectionIndex::Saved(i) => return Self::render_saved_tile(
                                                &grid.saved[i], metrics, &tile_weak, &tile_theme, radio_zh, window,cx),
                                        }
                                    };
                                    #[cfg(not(feature = "online_sources"))]
                                    let entry = &visible_entries[idx];
                                    Self::render_tile(
                                        entry,
                                        metrics,
                                        &nav,
                                        &tile_weak,
                                        pending_delete,
                                        &tile_theme,
                                        window,
                                        cx,
                                    )
                                },
                            )
                            .min_item_width(px(metrics.uniform_grid_min_item_width))
                            .fixed_item_height(px(metrics.cell_height))
                            .bottom_padding(px(metrics.bottom_margin)),
                        ),
                    )
                    .when_some(empty_label, |this, label| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .px(px(layout::GRID_X))
                                .child(
                                    div()
                                        .text_size(px(layout::EMPTY_MESSAGE_FONT_SIZE))
                                        .text_color(theme.text_secondary)
                                        .text_center()
                                        .child(label),
                                ),
                        )
                    }),
            )
            .child(name_popup)
    }
}

#[cfg(all(test, feature = "online_sources"))]
mod radio_favorite_tests {
    use super::{RadioFavorite, RadioProvider, RadioKind, radio_matches, radio_subtitle};
    use meliora_core::online_sources::radio_catalog::Identity;
    #[test]
    fn original_radio_filter_matches_title_artist_and_localized_provider_only() {
        let row = RadioFavorite {
            identity: Identity { provider: RadioProvider::Netease, kind: RadioKind::Podcast, id:"123".into(), podcast:None },
            title:"Diagnostic Jazz".into(), artist:"Test Producer".into(),
            tags:"not in original favorite filter".into(), codec:String::new(),
            bitrate:0, programs:8, duration:None, artwork:None,
        };
        assert!(radio_matches(&row,"jAZZ test",true));
        assert!(radio_matches(&row," PRODUCER ",false));
        assert!(radio_matches(&row,"网易云",true));
        assert!(radio_matches(&row,"NETEASE",false));
        assert!(!radio_matches(&row,"not in original",true));
        assert_eq!(radio_subtitle(&row,true).as_ref(),"网易云 · 播客");
    }
}

#[cfg(test)]
mod local_collection_favorite_tests{
    use super::{format_playlist_subtitle,load_playlist_entries};
    use meliora_library::{db,local_collection::{self,LocalCollectionKey},testing::{create_test_pool,seed_library}};
    #[tokio::test]
    async fn actual_my_lists_loader_identifies_local_favorite_snapshots(){
        let (_dir,pool)=create_test_pool("my-lists-local-favorite").await;
        seed_library(&pool,2,3,2).await;
        let manual=db::create_playlist(&pool,"Manual fixture").await.unwrap();
        let saved=local_collection::set_saved(&pool,LocalCollectionKey::Artist(1),true,
            &[3,4,5],"Unknown Artist","Artist").await.unwrap().playlist_id.unwrap();
        let entries=load_playlist_entries(pool.clone()).await.unwrap();
        let entry=entries.iter().find(|e|e.playlist.id==saved).unwrap();
        assert!(entry.saved_local);
        assert_eq!(entry.playlist.track_count,3);
        assert_eq!(format_playlist_subtitle(3,true,true).as_ref(),"本地收藏 · 3 首歌曲");
        assert_eq!(format_playlist_subtitle(1,true,false).as_ref(),"Local favorite · 1 track");
        assert!(!entries.iter().find(|e|e.playlist.id==manual).unwrap().saved_local);
        db::delete_playlist(&pool,saved).await.unwrap();
        assert!(!load_playlist_entries(pool).await.unwrap().iter().any(|e|e.playlist.id==saved));
    }
}
