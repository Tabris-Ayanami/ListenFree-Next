//! Windows Explorer-style multi-select context menu for song lists and grids.
//!
//! Shown whenever `selection.len() > 1` and the user right-clicks a selected row.
//! Clearly separates enabled batch actions (Play, Play Next, Add to Queue, Batch Download,
//! Add to Playlist, Batch Like, Remove from Playlist) from explicitly disabled single-item
//! actions (Go to Album, Go to Artist, Edit Tags, Reveal in Explorer, Match Lyrics).

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, Render, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div,
    prelude::FluentBuilder, px,
};
use meliora_core::toasts::{Toast, emit_toast};
use meliora_library::{
    db,
    mixed_playlist::{self, MixedPlaylistRow, OnlineTrackRef},
    playlist::announce_playlist_update,
    types::Track,
};
use meliora_playback::{interface::replace_queue, queue::QueueItemData};
use meliora_settings::SettingsGlobal;
use meliora_ui_core::{
    components::{
        context::CloseContextMenu,
        icons::{
            DISC, DOWNLOAD, FOLDER_SEARCH, HEART, LYRICS, PENCIL, PLAY, PLAYLIST_ADD,
            PLAYLIST_REMOVE, PLUS, USERS,
        },
        menu::{menu, menu_item, menu_separator},
    },
    glass::Material,
    selection::TrackSelectionState,
    theme::Theme,
};
use rustc_hash::FxHashSet;

use crate::ui::{
    app::Pool,
    availability::is_online_path,
    library::{
        EscapeBack,
        add_to_playlist::open_add_mixed_to_playlist,
        context_menus::{play_items_next, queue_items, track_show_in_file_manager_label},
    },
    models::{LIKED_SONGS_PLAYLIST_ID, Models, is_track_available_snapshot},
};

#[cfg(feature = "online_sources")]
use meliora_core::online_sources::catalog_search::CatalogItem;

fn is_zh(cx: &App) -> bool {
    let lang = &cx
        .global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language;
    lang.is_empty() || lang.starts_with("zh")
}

#[derive(Clone, Debug)]
pub enum BatchTrackItem {
    Local {
        track_id: i64,
        album_id: Option<i64>,
        location: PathBuf,
        duration: Option<i64>,
        is_available: bool,
        playlist_item_id: Option<i64>,
    },
    Online {
        track: OnlineTrackRef,
        online_entry_id: Option<i64>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct BatchContextMenuData {
    pub items: Vec<BatchTrackItem>,
    /// Present only inside an editable `PlaylistView`.
    pub playlist_id: Option<i64>,
}

impl BatchContextMenuData {
    pub fn from_local_tracks(tracks: &[Track], cx: &App) -> Self {
        let items = tracks
            .iter()
            .map(|track| BatchTrackItem::Local {
                track_id: track.id,
                album_id: track.album_id,
                location: track.location.clone(),
                duration: Some(track.duration),
                is_available: track.id > 0 && is_track_available_snapshot(cx, track),
                playlist_item_id: None,
            })
            .collect();
        Self {
            items,
            playlist_id: None,
        }
    }

    pub fn from_local_table_ids(ids: &[(i64, Option<i64>, String)], cx: &App) -> Self {
        let available_set = cx.global::<Models>().available_tracks.read(cx).clone();
        let items = ids
            .iter()
            .map(|(track_id, album_id, path)| {
                let location = PathBuf::from(path);
                let is_available = *track_id > 0
                    && (is_online_path(&location)
                        || available_set
                            .as_ref()
                            .map_or(true, |set| set.contains(track_id)));
                BatchTrackItem::Local {
                    track_id: *track_id,
                    album_id: *album_id,
                    location,
                    duration: None,
                    is_available,
                    playlist_item_id: None,
                }
            })
            .collect();
        Self {
            items,
            playlist_id: None,
        }
    }

    pub fn from_mixed_playlist(
        rows: &[MixedPlaylistRow],
        selection: &TrackSelectionState<i64>,
        playlist_id: i64,
        cx: &App,
    ) -> Self {
        let available_set = cx.global::<Models>().available_tracks.read(cx).clone();
        let items = rows
            .iter()
            .filter(|row| selection.contains(&row.selection_key()))
            .map(|row| match row {
                MixedPlaylistRow::Local { row, .. } => {
                    let location = PathBuf::from(&row.location);
                    let is_available = row.track_id > 0
                        && !row.location.is_empty()
                        && (is_online_path(&location)
                            || available_set
                                .as_ref()
                                .map_or(true, |set| set.contains(&row.track_id)));
                    BatchTrackItem::Local {
                        track_id: row.track_id,
                        album_id: (row.album_id > 0).then_some(row.album_id),
                        location,
                        duration: None,
                        is_available,
                        playlist_item_id: Some(row.playlist_item_id),
                    }
                }
                MixedPlaylistRow::Catalog(entry) => BatchTrackItem::Online {
                    track: entry.track.clone(),
                    online_entry_id: Some(entry.id),
                },
            })
            .collect();
        Self {
            items,
            playlist_id: Some(playlist_id),
        }
    }

    #[cfg(feature = "online_sources")]
    pub fn from_catalog_items(catalog_items: &[CatalogItem]) -> Self {
        let items = catalog_items
            .iter()
            .filter_map(|item| {
                let track = crate::ui::library::mixed_catalog::from_catalog(item)?;
                Some(BatchTrackItem::Online {
                    track,
                    online_entry_id: None,
                })
            })
            .collect();
        Self {
            items,
            playlist_id: None,
        }
    }
}

/// Render-only capability check (no credential decryption or I/O).
fn online_track_can_play_hint(track: &OnlineTrackRef, cx: &App) -> bool {
    #[cfg(feature = "online_sources")]
    {
        let identity_ready = track.provider != "tx"
            || track
                .source_fields
                .as_ref()
                .is_some_and(|f| f.valid_for("tx", &track.catalog_id));
        identity_ready
            && crate::ui::library::mixed_catalog::playback_available_id(&track.provider, cx)
    }
    #[cfg(not(feature = "online_sources"))]
    {
        let _ = (track, cx);
        false
    }
}

/// Render-only capability check for batch download availability.
fn online_track_can_download_hint(track: &OnlineTrackRef, cx: &App) -> bool {
    #[cfg(feature = "online_sources")]
    {
        crate::ui::library::mixed_catalog::to_catalog(track)
            .is_some_and(|item| crate::ui::downloads::item_can_download(&item, cx))
    }
    #[cfg(not(feature = "online_sources"))]
    {
        let _ = (track, cx);
        false
    }
}

/// Builds playable `QueueItemData` in visual order on click (never called during render).
fn build_queue_items(items: &[BatchTrackItem], cx: &App) -> (Vec<QueueItemData>, usize) {
    let mut out = Vec::with_capacity(items.len());
    let mut skipped_online = 0usize;

    #[cfg(feature = "online_sources")]
    let mut authorities = std::collections::HashMap::new();

    for item in items {
        match item {
            BatchTrackItem::Local {
                track_id,
                album_id,
                location,
                duration,
                is_available,
                ..
            } => {
                if !*is_available || location.as_os_str().is_empty() {
                    continue;
                }
                let q = QueueItemData::new(location.clone(), Some(*track_id), *album_id);
                if let Some(d) = duration {
                    q.set_known_duration(Some(*d));
                }
                out.push(q);
            }
            BatchTrackItem::Online { track, .. } => {
                #[cfg(feature = "online_sources")]
                {
                    use crate::ui::library::mixed_catalog::{self, CatalogPlaybackAuthority};
                    let resolved = mixed_catalog::to_catalog(track).and_then(|catalog| {
                        authorities
                            .entry(catalog.provider)
                            .or_insert_with(|| {
                                CatalogPlaybackAuthority::for_play(catalog.provider, cx)
                            })
                            .as_ref()?
                            .queue_item(&catalog)
                    });
                    if let Some(q) = resolved {
                        out.push(q);
                    } else {
                        skipped_online += 1;
                    }
                }
                #[cfg(not(feature = "online_sources"))]
                {
                    let _ = (track, cx);
                    skipped_online += 1;
                }
            }
        }
    }

    (out, skipped_online)
}

fn emit_playback_notice(cx: &App, playable: usize, skipped_online: usize) {
    if skipped_online == 0 && playable > 0 {
        return;
    }
    let zh = is_zh(cx);
    let msg = if playable == 0 {
        if zh {
            "所选歌曲均暂不可播放，未更改队列。".to_owned()
        } else {
            "None of the selected tracks can be played; queue unchanged.".to_owned()
        }
    } else if zh {
        format!("已跳过 {skipped_online} 首暂不可播放的在线歌曲。")
    } else {
        format!("Skipped {skipped_online} unavailable online tracks.")
    };
    emit_toast(Toast::info(msg.into()));
}

fn collect_playlist_payload(items: &[BatchTrackItem]) -> (Vec<i64>, Vec<OnlineTrackRef>) {
    let mut local_seen = FxHashSet::default();
    let mut local_ids = Vec::new();
    let mut online_seen = FxHashSet::default();
    let mut online_tracks = Vec::new();

    for item in items {
        match item {
            BatchTrackItem::Local {
                track_id,
                is_available,
                ..
            } => {
                if *is_available && *track_id > 0 && local_seen.insert(*track_id) {
                    local_ids.push(*track_id);
                }
            }
            BatchTrackItem::Online { track, .. } => {
                if online_seen.insert((track.provider.clone(), track.catalog_id.clone())) {
                    online_tracks.push(track.clone());
                }
            }
        }
    }

    (local_ids, online_tracks)
}

fn batch_like_items(items: &[BatchTrackItem], cx: &mut App) {
    let (local_ids, online_tracks) = collect_playlist_payload(items);
    let total = local_ids.len() + online_tracks.len();
    if total == 0 {
        return;
    }

    let pool = cx.global::<Pool>().0.clone();
    let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();
    let zh = is_zh(cx);

    cx.spawn(async move |cx| {
        let task = meliora_core::RUNTIME.spawn(async move {
            if !local_ids.is_empty() {
                db::add_tracks_to_playlist_if_missing(&pool, LIKED_SONGS_PLAYLIST_ID, &local_ids)
                    .await?;
            }
            for track in online_tracks {
                let _ = mixed_playlist::add(&pool, LIKED_SONGS_PLAYLIST_ID, track).await?;
            }
            Ok::<(), sqlx::Error>(())
        });

        match task.await {
            Ok(Ok(())) => {
                announce_playlist_update(&playlist_tracker, cx, LIKED_SONGS_PLAYLIST_ID);
                let msg = if zh {
                    format!("已收藏 {total} 首歌曲")
                } else {
                    format!("Added {total} tracks to favorites")
                };
                emit_toast(Toast::info(msg.into()));
            }
            Ok(Err(err)) => {
                tracing::error!("batch like failed: {err:?}");
            }
            Err(err) => {
                tracing::error!("batch like task panicked: {err:?}");
            }
        }
    })
    .detach();
}

fn batch_remove_from_playlist(playlist_id: i64, items: &[BatchTrackItem], cx: &mut App) {
    let mut local_item_ids = Vec::new();
    let mut online_entry_ids = Vec::new();

    for item in items {
        match item {
            BatchTrackItem::Local {
                playlist_item_id: Some(id),
                ..
            } => local_item_ids.push(*id),
            BatchTrackItem::Online {
                online_entry_id: Some(id),
                ..
            } => online_entry_ids.push(*id),
            _ => {}
        }
    }

    if local_item_ids.is_empty() && online_entry_ids.is_empty() {
        return;
    }

    let pool = cx.global::<Pool>().0.clone();
    let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();

    cx.spawn(async move |cx| {
        let task = meliora_core::RUNTIME.spawn(async move {
            for item_id in local_item_ids {
                db::remove_playlist_item(&pool, item_id).await?;
            }
            for entry_id in online_entry_ids {
                let _ = mixed_playlist::remove(&pool, playlist_id, entry_id).await?;
            }
            Ok::<(), sqlx::Error>(())
        });

        match task.await {
            Ok(Ok(())) => {
                announce_playlist_update(&playlist_tracker, cx, playlist_id);
            }
            Ok(Err(err)) => {
                tracing::error!("batch remove from playlist failed: {err:?}");
            }
            Err(err) => {
                tracing::error!("batch remove from playlist task panicked: {err:?}");
            }
        }
    })
    .detach();
}

#[derive(IntoElement)]
pub struct BatchContextMenu {
    data: BatchContextMenuData,
}

impl BatchContextMenu {
    pub fn new(data: BatchContextMenuData) -> Self {
        Self { data }
    }
}

impl RenderOnce for BatchContextMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let zh = is_zh(cx);
        let theme = cx.global::<Theme>();
        let header_color = theme.text_secondary;

        let total = self.data.items.len();
        let mut playable_count = 0usize;
        let mut online_total = 0usize;
        let mut downloadable_count = 0usize;
        let mut playlist_addable_count = 0usize;
        let mut removable_count = 0usize;

        for item in &self.data.items {
            match item {
                BatchTrackItem::Local {
                    track_id,
                    is_available,
                    playlist_item_id,
                    ..
                } => {
                    if *is_available {
                        playable_count += 1;
                        if *track_id > 0 {
                            playlist_addable_count += 1;
                        }
                    }
                    if playlist_item_id.is_some() {
                        removable_count += 1;
                    }
                }
                BatchTrackItem::Online {
                    track,
                    online_entry_id,
                } => {
                    online_total += 1;
                    playlist_addable_count += 1;
                    if online_track_can_play_hint(track, cx) {
                        playable_count += 1;
                    }
                    if online_track_can_download_hint(track, cx) {
                        downloadable_count += 1;
                    }
                    if online_entry_id.is_some() {
                        removable_count += 1;
                    }
                }
            }
        }

        let summary_label: SharedString = if zh {
            format!("已选择 {total} 首歌曲").into()
        } else {
            format!("{total} tracks selected").into()
        };

        let play_label: SharedString = if zh {
            format!("播放选中的 {total} 首").into()
        } else {
            format!("Play {total} selected").into()
        };
        let play_next_label: SharedString = if zh {
            format!("下一首播放（{total} 首）").into()
        } else {
            format!("Play next ({total})").into()
        };
        let add_queue_label: SharedString = if zh {
            format!("添加到播放队列（{total} 首）").into()
        } else {
            format!("Add {total} to queue").into()
        };

        let download_enabled = downloadable_count > 0;
        let download_label: SharedString = if download_enabled {
            if zh {
                format!("批量下载（{downloadable_count} 首在线歌曲）").into()
            } else {
                format!("Download {downloadable_count} tracks").into()
            }
        } else if online_total == 0 {
            if zh {
                "批量下载（仅支持在线歌曲）".into()
            } else {
                "Download (online tracks only)".into()
            }
        } else if zh {
            "批量下载（需启用音源与下载）".into()
        } else {
            "Download (enable source & downloads)".into()
        };

        let add_playlist_label: SharedString = if zh {
            format!("添加到歌单（{total} 首）").into()
        } else {
            format!("Add {total} to playlist").into()
        };
        let like_label: SharedString = if zh {
            format!("批量喜欢 / 收藏（{total} 首）").into()
        } else {
            format!("Like {total} tracks").into()
        };
        let remove_playlist_label: SharedString = if zh {
            format!("从当前歌单移除（{removable_count} 首）").into()
        } else {
            format!("Remove {removable_count} from playlist").into()
        };

        let view_album_label: SharedString = if zh { "查看专辑" } else { "View album" }.into();
        let view_artist_label: SharedString = if zh { "查看艺术家" } else { "View artist" }.into();
        let edit_tags_label: SharedString = if zh {
            "编辑信息 / 读取标签"
        } else {
            "Edit tags"
        }
        .into();
        let reveal_label = track_show_in_file_manager_label();
        let match_lyrics_label: SharedString = if zh { "歌词匹配" } else { "Match lyrics" }.into();

        let items_for_play = self.data.items.clone();
        let items_for_next = self.data.items.clone();
        let items_for_queue = self.data.items.clone();
        let items_for_download = self.data.items.clone();
        let items_for_playlist = self.data.items.clone();
        let items_for_like = self.data.items.clone();
        let items_for_remove = self.data.items;
        let playlist_id = self.data.playlist_id;

        let summary_header = div()
            .px(px(10.0))
            .py(px(5.0))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(header_color)
            .child(summary_label);

        menu()
            .item(summary_header)
            .item(menu_separator())
            .item(
                menu_item("batch_play", Some(PLAY), play_label, move |_, _, cx| {
                    let (queue_items, skipped) = build_queue_items(&items_for_play, cx);
                    emit_playback_notice(cx, queue_items.len(), skipped);
                    if !queue_items.is_empty() {
                        replace_queue(queue_items, cx);
                    }
                })
                .disabled(playable_count == 0),
            )
            .item(
                menu_item(
                    "batch_play_next",
                    None::<SharedString>,
                    play_next_label,
                    move |_, _, cx| {
                        let (queue_items, skipped) = build_queue_items(&items_for_next, cx);
                        emit_playback_notice(cx, queue_items.len(), skipped);
                        if !queue_items.is_empty() {
                            play_items_next(cx, queue_items);
                        }
                    },
                )
                .disabled(playable_count == 0),
            )
            .item(
                menu_item(
                    "batch_add_to_queue",
                    Some(PLUS),
                    add_queue_label,
                    move |_, _, cx| {
                        let (items, skipped) = build_queue_items(&items_for_queue, cx);
                        emit_playback_notice(cx, items.len(), skipped);
                        if !items.is_empty() {
                            queue_items(cx, items);
                        }
                    },
                )
                .disabled(playable_count == 0),
            )
            .item(
                menu_item(
                    "batch_download",
                    Some(DOWNLOAD),
                    download_label,
                    move |_, _, cx| {
                        #[cfg(feature = "online_sources")]
                        {
                            let downloadable: Vec<CatalogItem> = items_for_download
                                .iter()
                                .filter_map(|item| match item {
                                    BatchTrackItem::Online { track, .. } => {
                                        let catalog =
                                            crate::ui::library::mixed_catalog::to_catalog(track)?;
                                        crate::ui::downloads::item_can_download(&catalog, cx)
                                            .then_some(catalog)
                                    }
                                    BatchTrackItem::Local { .. } => None,
                                })
                                .collect();
                            if !downloadable.is_empty() {
                                crate::ui::downloads::choose(downloadable, cx);
                            }
                        }
                        #[cfg(not(feature = "online_sources"))]
                        let _ = (&items_for_download, cx);
                    },
                )
                .disabled(!download_enabled),
            )
            .item(menu_separator())
            .item(
                menu_item(
                    "batch_add_to_playlist",
                    Some(PLAYLIST_ADD),
                    add_playlist_label,
                    move |_, _, cx| {
                        let (local_ids, online_tracks) =
                            collect_playlist_payload(&items_for_playlist);
                        if !local_ids.is_empty() || !online_tracks.is_empty() {
                            open_add_mixed_to_playlist(local_ids, online_tracks, cx);
                        }
                    },
                )
                .disabled(playlist_addable_count == 0),
            )
            .item(
                menu_item(
                    "batch_like",
                    Some(HEART),
                    like_label,
                    move |_, _, cx| {
                        batch_like_items(&items_for_like, cx);
                    },
                )
                .disabled(playlist_addable_count == 0),
            )
            .when_some(playlist_id, |m, pid| {
                m.item(
                    menu_item(
                        "batch_remove_from_playlist",
                        Some(PLAYLIST_REMOVE),
                        remove_playlist_label,
                        move |_, _, cx| {
                            batch_remove_from_playlist(pid, &items_for_remove, cx);
                        },
                    )
                    .disabled(removable_count == 0),
                )
            })
            .item(menu_separator())
            // Explicitly visible but disabled single-track actions (Windows Explorer semantics).
            .item(
                menu_item("batch_view_album", Some(DISC), view_album_label, |_, _, _| {})
                    .disabled(true),
            )
            .item(
                menu_item(
                    "batch_view_artist",
                    Some(USERS),
                    view_artist_label,
                    |_, _, _| {},
                )
                .disabled(true),
            )
            .item(
                menu_item(
                    "batch_edit_tags",
                    Some(PENCIL),
                    edit_tags_label,
                    |_, _, _| {},
                )
                .disabled(true),
            )
            .item(
                menu_item(
                    "batch_reveal",
                    Some(FOLDER_SEARCH),
                    reveal_label,
                    |_, _, _| {},
                )
                .disabled(true),
            )
            .item(
                menu_item(
                    "batch_match_lyrics",
                    Some(LYRICS),
                    match_lyrics_label,
                    |_, _, _| {},
                )
                .disabled(true),
            )
    }
}

/// Imperatively opened floating overlay hosting [`BatchContextMenu`] for views that open
/// row menus from `on_mouse_down(MouseButton::Right)` (e.g. `OnlineCatalog` and mixed
/// playlist online rows).
pub struct BatchMenuOverlay {
    open: Option<(Point<Pixels>, BatchContextMenuData)>,
    focus_handle: FocusHandle,
    return_focus: Option<FocusHandle>,
}

impl BatchMenuOverlay {
    pub fn new(cx: &mut App, return_focus: Option<FocusHandle>) -> Entity<Self> {
        cx.new(|cx| Self {
            open: None,
            focus_handle: cx.focus_handle(),
            return_focus,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open_at(
        &mut self,
        position: Point<Pixels>,
        data: BatchContextMenuData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = Some((position, data));
        self.focus_handle.focus(window, cx);
        cx.notify();
        window.refresh();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            cx.notify();
        }
    }

    fn close_and_restore_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            if let Some(handle) = self.return_focus.as_ref() {
                handle.focus(window, cx);
            }
            cx.notify();
        }
    }
}

impl Render for BatchMenuOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((pos, data)) = self.open.as_ref().cloned() else {
            return div().into_any_element();
        };

        let theme = cx.global::<Theme>();
        let radius = theme.radius_md;
        let border_color = theme.elevated_border_color;
        let bg = Material::Popover.tint_color(theme.elevated_background);
        let text_color = theme.text;

        let menu_body: AnyElement = div()
            .occlude()
            .border_1()
            .shadow_lg()
            .rounded(px(radius))
            .border_color(border_color)
            .bg(bg)
            .backdrop_filter(Material::Popover.filters())
            .text_color(text_color)
            .id("batch-context-menu")
            .track_focus(&self.focus_handle)
            .role(Role::Menu)
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_and_restore_focus(window, cx);
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.close_and_restore_focus(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseContextMenu, window, cx| {
                this.close_and_restore_focus(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &EscapeBack, window, cx| {
                if this.open.is_some() {
                    this.close_and_restore_focus(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" && this.open.is_some() {
                    this.close_and_restore_focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(BatchContextMenu::new(data))
            .into_any_element();

        anchored()
            .position(pos)
            .child(deferred(menu_body))
            .into_any_element()
    }
}
