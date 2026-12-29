//! Original SongRow layout for catalog entries, using the same responsive
//! geometry as local rows. Unlike local rows it never fabricates a Track/path.
use super::{PlaylistView, activate_mixed_playlist_row, mixed_item, song_table_layout::SongTableLayout};
use crate::ui::components::drag_drop::{
    DragDropItemState, DragDropListManager, DragPreview, DropIndicator, TrackDragData,
};
use crate::ui::{
    app::Pool,
    components::icons::{
        LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon,
    },
    library::context_menus::batch::{BatchContextMenuData, BatchMenuOverlay},
    models::Models,
};
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder, px, rgba,
};
use meliora_library::mixed_playlist::{self, MixedPlaylistRow, OnlinePlaylistEntry};
use meliora_ui_core::selection::{
    TrackSelectionState, is_primary_modifier, should_activate_double_click,
};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub(crate) struct CatalogPlaylistDrag {
    pub playlist_id: i64,
    pub item_id: i64,
    pub source_index: usize,
    pub generation: u64,
    pub track: meliora_library::mixed_playlist::OnlineTrackRef,
}

#[cfg(feature = "online_sources")]
use crate::ui::library::mixed_catalog;
#[cfg(feature = "online_sources")]
use crate::ui::search::listenfree_song_context::{
    ActionCapability, ListenFreeSongContextMenu, ProviderId, SongContextCapabilities,
    SongContextCommand, SongContextEvent, SongContextLocale, SongContextSnapshot,
    SongContextTarget, SongContextTheme, SongTrackFlags, TrackStableId,
};

#[cfg(feature = "online_sources")]
pub(crate) type Menu = Entity<ListenFreeSongContextMenu>;
#[cfg(not(feature = "online_sources"))]
pub(crate) type Menu = ();

#[cfg(feature = "online_sources")]
pub(super) fn new_menu(
    cx: &mut App,
    view: gpui::WeakEntity<PlaylistView>,
    focus: FocusHandle,
) -> Menu {
    let entity = cx.new(|cx| {
        ListenFreeSongContextMenu::new(Arc::new(SongContextSnapshot::default()), cx)
            .with_id("mixed-playlist-song-menu")
    });
    entity.update(cx, |menu, _| {
        menu.set_return_focus_handle(Some(focus));
        menu.set_on_event(std::rc::Rc::new(move |event, _, cx| {
            if let SongContextEvent::CommandRequested {
                command, context, ..
            } = event
            {
                let _ = view.update(cx, |view, cx| {
                    view.catalog_menu_command(command, context, cx)
                });
            }
        }));
    });
    entity
}
#[cfg(not(feature = "online_sources"))]
pub(super) fn new_menu(_: &mut App, _: gpui::WeakEntity<PlaylistView>, _: FocusHandle) -> Menu {}

#[cfg(feature = "online_sources")]
pub(super) fn overlay(menu: &Menu) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .child(menu.clone())
        .into_any_element()
}
#[cfg(not(feature = "online_sources"))]
pub(super) fn overlay(_: &Menu) -> AnyElement {
    div().into_any_element()
}

fn notify_unavailable(cx: &App) {
    let zh = cx
        .global::<meliora_settings::SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh");
    meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
        (if zh {
            "当前在线曲目暂不可播放，请先在设置 → 音源中导入并启用对应音源。"
        } else {
            "This online track cannot be played yet. Import and select a matching source in Settings -> Sources."
        })
        .into(),
    ));
}
pub(super) fn activate(cx: &mut App, rows: &[MixedPlaylistRow], key: i64, replace_allowed: bool) {
    if !rows.iter().any(|r| r.selection_key() == key) {
        return;
    }
    if !activate_mixed_playlist_row(cx, rows, key, replace_allowed, None) {
        notify_unavailable(cx);
    }
}
fn remove(cx: &mut App, playlist_id: i64, id: i64) {
    let pool = cx.global::<Pool>().0.clone();
    let tracker = cx.global::<Models>().playlist_tracker.clone();
    cx.spawn(async move |cx| {
        match meliora_core::RUNTIME
            .spawn(async move { mixed_playlist::remove(&pool, playlist_id, id).await })
            .await
        {
            Ok(Ok(true)) => {
                meliora_library::playlist::announce_playlist_update(&tracker, cx, playlist_id)
            }
            Ok(Ok(false)) => {}
            _ => cx.update(|cx| {
                meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::info(
                    (if cx
                        .global::<meliora_settings::SettingsGlobal>()
                        .model
                        .read(cx)
                        .interface
                        .language
                        .starts_with("zh")
                    {
                        "移除在线曲目失败。"
                    } else {
                        "Could not remove online track."
                    })
                    .into(),
                ))
            }),
        }
    })
    .detach();
}
#[cfg(feature = "online_sources")]
pub(super) fn command(
    cx: &mut App,
    playlist_id: i64,
    rows: &[MixedPlaylistRow],
    key: i64,
    command: SongContextCommand,
) {
    let Some(MixedPlaylistRow::Catalog(row)) = rows.iter().find(|r| r.selection_key() == key)
    else {
        return;
    };
    match command {
        SongContextCommand::Download=>{if let Some(item)=mixed_catalog::to_catalog(&row.track){crate::ui::downloads::choose(vec![item],cx);}}
        SongContextCommand::Favorite => {
            if let Some(item) = mixed_catalog::to_catalog(&row.track) {
                mixed_catalog::toggle_like(item, cx);
            }
        }
        SongContextCommand::RemoveFromPlaylist => remove(cx, playlist_id, row.id),
        SongContextCommand::AddToPlaylist => {
            crate::ui::library::add_to_playlist::open_add_online_to_playlist(row.track.clone(), cx)
        }
        SongContextCommand::PlayNow => {
            activate(cx, rows, key, true);
        }
        SongContextCommand::PlayNext | SongContextCommand::AddToQueue => {
            let Some(item) = mixed_item(&MixedPlaylistRow::Catalog(row.clone()), cx) else {
                notify_unavailable(cx);
                return;
            };
            match command {
                SongContextCommand::PlayNext => {
                    crate::ui::library::context_menus::play_next(cx, item)
                }
                SongContextCommand::AddToQueue => {
                    crate::ui::library::context_menus::queue_item(cx, item)
                }
                _ => {}
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    cx: &mut App,
    entry: OnlinePlaylistEntry,
    idx: usize,
    playlist_id: i64,
    snapshot: Arc<Vec<MixedPlaylistRow>>,
    metrics: Entity<SongTableLayout>,
    selection: Entity<TrackSelectionState<i64>>,
    focused: Entity<bool>,
    focus: FocusHandle,
    menu: Menu,
    batch_menu: Entity<BatchMenuOverlay>,
    generation: u64,
    drag_manager: Entity<DragDropListManager>,
) -> AnyElement {
    let m = *metrics.read(cx);
    let theme = meliora_ui_core::canvas_background::theme(cx).clone();
    let primary = theme.text;
    let secondary = theme.text_secondary;
    let key = -entry.id;
    let selected_now = selection.read(cx).contains(&key);
    let focus_flag = *focused.read(cx);
    #[cfg(feature = "online_sources")]
    let identity_ready = entry.track.provider != "tx" || entry.track.source_fields.as_ref()
        .is_some_and(|fields| fields.valid_for("tx", &entry.track.catalog_id));
    #[cfg(feature = "online_sources")]
    let can_play=identity_ready && mixed_catalog::playback_available_id(&entry.track.provider,cx);
    #[cfg(feature = "online_sources")]
    let current=mixed_catalog::is_current_catalog_key(&entry.track.provider,&entry.track.catalog_id,cx);
    #[cfg(not(feature = "online_sources"))]
    let (can_play,current)=(false,false);
    #[cfg(feature="online_sources")]
    let can_download=identity_ready && mixed_catalog::to_catalog(&entry.track).is_some_and(|item|crate::ui::downloads::can_request(item.provider,cx));
    #[cfg(not(feature="online_sources"))]
    let can_download=false;
    #[cfg(feature="online_sources")]
    let download_rows=snapshot.clone();
    #[cfg(feature = "online_sources")]
    let liked = mixed_catalog::is_liked(&entry.track.provider, &entry.track.catalog_id, cx);
    #[cfg(not(feature = "online_sources"))]
    let liked = playlist_id == crate::ui::models::LIKED_SONGS_PLAYLIST_ID;
    let zh = cx
        .global::<meliora_settings::SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .language
        .starts_with("zh");
    let group: SharedString = format!("mixed-song-{}", entry.id).into();
    let subtitle = if m.tight && !entry.track.album.is_empty() {
        format!("{} · {}", entry.track.artist, entry.track.album)
    } else {
        entry.track.artist.clone()
    };
    let duration = entry
        .track
        .duration_ms
        .map(|ms| format!("{}:{:02}", ms / 60000, ms / 1000 % 60))
        .unwrap_or_default();
    let selection_row = selection.clone();
    let selection_play = selection.clone();
    let selection_rclick = selection;
    let focus_row = focus.clone();
    let focus_play = focus.clone();
    let focus_rclick = focus;
    let play_rows = snapshot.clone();
    let play_button_rows = snapshot.clone();
    let rclick_rows = snapshot.clone();
    let title = entry.track.title.clone();
    let mut cover = div()
        .absolute()
        .left(px(m.cover_x))
        .top(px((m.row_height - m.cover_size) / 2.))
        .size(px(m.cover_size))
        .rounded(px(m.cover_radius))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .inset(px(1.0))
                .rounded(px((m.cover_radius - 1.0).max(0.0)))
                .bg(gpui::rgb(0x8597a5))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(LISTENFREE_MUSIC)
                        .size(px(17.))
                        .text_color(rgba(0xffffffe0)),
                ),
        );
    #[cfg(feature = "online_sources")]
    if let Some(url) = entry
        .track
        .artwork
        .as_deref()
        .and_then(meliora_core::online_sources::catalog_search::catalog_cover_url)
    {
        cover = cover.child(div().absolute().inset_0().child(
            crate::ui::search::online_catalog::render_catalog_cover(
                &format!("mixed-cover-{}", entry.id),
                url.as_str(),
                m.cover_size,
                m.cover_radius,
                128,
            ),
        ));
    }
    #[cfg(feature = "online_sources")]
    let like_track = entry.track.clone();
    let mut like = div()
        .id(("mixed-like", entry.id as u64))
        .w(px(m.action_slot_width))
        .h(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(if liked {
                LISTENFREE_HEART_FILLED
            } else {
                LISTENFREE_HEART
            })
            .size(px(18.))
            .text_color(if liked { theme.liked_song } else { secondary }),
        );
    #[cfg(feature = "online_sources")]
    {
        like = like.cursor_pointer().on_click(move |_, _, cx| {
            cx.stop_propagation();
            if let Some(item) = mixed_catalog::to_catalog(&like_track) {
                mixed_catalog::toggle_like(item, cx);
            }
        });
    }
    #[cfg(not(feature = "online_sources"))]
    {
        like = like.opacity(0.3);
    }
    let next_entry = entry.clone();
    let next = div()
        .id(("mixed-next", entry.id as u64))
        .w(px(m.action_slot_width))
        .h(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .when(can_play, |d| d.cursor_pointer())
        .when(!can_play, |d| d.opacity(0.3))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            if let Some(item) = mixed_item(&MixedPlaylistRow::Catalog(next_entry.clone()), cx) {
                crate::ui::library::context_menus::play_next(cx, item)
            } else {
                notify_unavailable(cx)
            }
        })
        .child(
            icon("!bundled:icons/listenfree-playNext.svg")
                .size(px(18.))
                .text_color(secondary),
        );
    let actions = div()
        .absolute()
        .left(px(m.actions_x))
        .top_0()
        .bottom_0()
        .w(px(m.actions_width))
        .flex()
        .items_center()
        .when(!selected_now, |d| {
            d.opacity(0.).group_hover(group.clone(), |x| x.opacity(1.))
        })
        .child(
            div().id(("mixed-download",entry.id as u64))
                .w(px(m.action_slot_width))
                .h(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .when(!can_download,|d|d.opacity(0.3))
                .when(can_download,|d|{
                    #[cfg(feature="online_sources")]
                    {d.cursor_pointer().on_click(move|_,_,cx|{
                        cx.stop_propagation();command(cx,playlist_id,&download_rows,key,SongContextCommand::Download);
                    })}
                    #[cfg(not(feature="online_sources"))]
                    {d}
                })
                .child(
                    icon("!bundled:icons/listenfree-download.svg")
                        .size(px(18.))
                        .text_color(secondary),
                ),
        )
        .child(like)
        .child(next);
    let mut row = div()
        .id(("mixed-song", entry.id as u64))
        .group(group.clone())
        .relative()
        .w_full()
        .h(px(m.row_height))
        .rounded(px(m.row_radius))
        .text_color(primary)
        .when(selected_now, |d| d.bg(theme.queue_item_selected))
        .when(!selected_now && current, |d| d.bg(theme.queue_item_current))
        .when(!selected_now && !current, |d| {
            d.hover(|s| s.bg(theme.nav_button_hover))
        })
        .when(selected_now && focus_flag, |d| {
            d.border_1().border_color(theme.text_link)
        })
        .on_click(move |event: &ClickEvent, window, cx| {
            let mods = event.modifiers();
            let ctrl = is_primary_modifier(mods.control, mods.platform);
            let shift = mods.shift;
            let ordered: Vec<i64> = play_rows.iter().map(MixedPlaylistRow::selection_key).collect();
            selection_row.update(cx, |sel, cx| {
                if sel.click(key, ctrl, shift, &ordered) {
                    cx.notify();
                }
            });
            focus_row.focus(window, cx);
            if should_activate_double_click(event.click_count(), ctrl, shift) {
                activate(cx, &play_rows, key, true);
            }
        })
        .child(
            div()
                .absolute()
                .left(px(m.row_num_x))
                .top_0()
                .bottom_0()
                .w(px(m.row_num_width))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(m.number_font_size))
                .text_color(secondary)
                .group_hover(group.clone(), |s| s.opacity(0.))
                .child((idx + 1).to_string()),
        )
        .child(
            div()
                .id(("mixed-play", entry.id as u64))
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(m.number_width))
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.)
                .group_hover(group.clone(), |s| {
                    s.opacity(if can_play { 1. } else { 0.35 })
                })
                .when(can_play, |d| d.cursor_pointer())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    selection_play.update(cx, |sel, cx| {
                        if sel.select_single(key) {
                            cx.notify();
                        }
                    });
                    focus_play.focus(window, cx);
                    activate(cx, &play_button_rows, key, true);
                })
                .child(icon(LISTENFREE_PLAY).size(px(16.)).text_color(primary)),
        )
        .child(cover)
        .child(
            div()
                .absolute()
                .left(px(m.title_x))
                .top_0()
                .bottom_0()
                .w(px(m.title_width))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(m.title_font_size))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(m.subtitle_font_size))
                        .text_color(secondary)
                        .truncate()
                        .child(subtitle),
                ),
        )
        .child(actions)
        .when(!m.tight, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(m.row_album_x))
                    .top_0()
                    .bottom_0()
                    .w(px(m.row_album_width))
                    .flex()
                    .items_center()
                    .text_size(px(m.album_font_size))
                    .text_color(secondary)
                    .truncate()
                    .child(entry.track.album.clone()),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(m.time_x))
                .top_0()
                .bottom_0()
                .w(px(m.time_width))
                .flex()
                .items_center()
                .justify_end()
                .text_size(px(m.time_font_size))
                .text_color(secondary)
                .child(duration),
        );
    {
        #[cfg(feature = "online_sources")]
        let provider = entry.track.provider.clone();
        #[cfg(feature = "online_sources")]
        let id = entry.track.catalog_id.clone();
        #[cfg(feature = "online_sources")]
        let locale = if zh {
            SongContextLocale::Chinese
        } else {
            SongContextLocale::English
        };
        #[cfg(feature = "online_sources")]
        let dark = (primary.red + primary.green + primary.blue) > 1.5;
        #[cfg(not(feature = "online_sources"))]
        let _ = (menu, zh);

        row = row.on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            selection_rclick.update(cx, |sel, cx| {
                if sel.right_click(key) {
                    cx.notify();
                }
            });
            focus_rclick.focus(window, cx);

            let is_multi = {
                let sel = selection_rclick.read(cx);
                sel.len() > 1 && sel.contains(&key)
            };
            if is_multi {
                #[cfg(feature = "online_sources")]
                menu.update(cx, |m, cx| {
                    if m.is_open() {
                        m.sync_snapshot(Arc::new(SongContextSnapshot::default()), cx);
                    }
                });
                let batch_data = {
                    let app: &App = cx;
                    BatchContextMenuData::from_mixed_playlist(
                        &rclick_rows,
                        selection_rclick.read(app),
                        playlist_id,
                        app,
                    )
                };
                batch_menu.update(cx, |bm, cx| bm.open_at(ev.position, batch_data, window, cx));
                return;
            }

            batch_menu.update(cx, |bm, cx| bm.close(cx));
            #[cfg(feature = "online_sources")]
            {
                let mut caps = SongContextCapabilities::online_metadata_only(locale);
                caps.favorite = ActionCapability::Enabled;
                caps.add_to_playlist = ActionCapability::Enabled;
                caps.remove_from_playlist = ActionCapability::Enabled;
                if can_download {
                    caps.download = ActionCapability::Enabled;
                }
                if can_play {
                    caps.play_now = ActionCapability::Enabled;
                    caps.play_next = ActionCapability::Enabled;
                    caps.add_to_queue = ActionCapability::Enabled;
                }
                menu.update(cx, |m, cx| {
                    m.sync_snapshot(
                        Arc::new(SongContextSnapshot {
                            generation,
                            playlist_mode: true,
                            locale,
                            theme: SongContextTheme { dark_mode: dark },
                            capabilities: caps,
                            ..Default::default()
                        }),
                        cx,
                    );
                    let target = SongContextTarget::new(
                        ProviderId::new(provider.as_str()),
                        TrackStableId::new(id.clone()),
                        idx,
                        generation,
                        SongTrackFlags::online(),
                    );
                    if m.open_at(ev.position.x.into(), ev.position.y.into(), target, cx)
                        .is_ok()
                    {
                        m.focus_handle().focus(window, cx);
                    }
                });
                window.refresh();
            }
        });
    }
    let drag_state = DragDropItemState::for_index(drag_manager.read(cx), idx);
    let drag_title: SharedString = entry.track.title.clone().into();
    let drag = CatalogPlaylistDrag {
        playlist_id,
        item_id: entry.id,
        source_index: idx,
        generation,
        track: entry.track,
    };
    div()
        .id(("mixed-song-item", drag.item_id as u64))
        .w_full()
        .h(px(m.row_height))
        .relative()
        .when(drag_state.is_being_dragged, |d| d.opacity(0.5))
        .drag_over::<TrackDragData>(|style, _, _, _| style.bg(rgba(0x88888822)))
        .drag_over::<CatalogPlaylistDrag>(|style, _, _, _| style.bg(rgba(0x88888822)))
        .on_drag(drag, move |_, _, _, cx| {
            DragPreview::new(cx, drag_title.clone())
        })
        .child(row)
        .child(DropIndicator::with_state(
            drag_state.is_drop_target_before,
            drag_state.is_drop_target_after,
            theme.button_primary,
        ))
        .into_any_element()
}
