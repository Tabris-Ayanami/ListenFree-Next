use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui::{prelude::FluentBuilder, *};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;

use super::{
    OnSelectHandler,
    table_data::{
        Column, ContextMenuBuilder, GridContext, MIN_COLUMN_WIDTH, SongActionLabels, SongRowDisplay,
        SongRowLayoutMetrics, TABLE_IMAGE_COLUMN_WIDTH, TableData, TableDragData,
        apply_row_selection, with_drag_handlers, wrap_with_context_menu,
    },
};
use crate::{
    components::{
        icons::{DOWNLOAD, HEART, HEART_FILLED, MUSIC, PLAY, PLAYLIST_ADD, icon},
        tooltip::build_tooltip,
    },
    models::{HasLikedState, PlaybackInfo, is_song_liked, subscribe_liked_updates, toggle_like},
    selection::{TrackSelectionState, is_primary_modifier, should_activate_double_click},
    theme::Theme,
};

/// 每个行单元格的固定高度；与表头高度一致。也是外壳在缓存本行视图时传进来的外部高度
/// （缓存路径从不测量内容）。
pub const ROW_HEIGHT: f32 = 36.0;

/// Optional state passed into [`TableItem::new`] when a table opts into ListenFree song rows.
pub(super) struct SongItemState<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    pub(super) row_index: usize,
    pub(super) compact: bool,
    pub(super) selection: Entity<TrackSelectionState<T::Identifier>>,
    pub(super) items: Arc<Vec<T::Identifier>>,
    pub(super) list_focused: Entity<bool>,
    pub(super) table_focus_handle: FocusHandle,
}

/// Pre-formatted 1-based ordinals for rows 1..=512 to avoid heap allocations while scrolling.
fn song_ordinal_label(index: usize) -> SharedString {
    static LABELS: OnceLock<Vec<SharedString>> = OnceLock::new();
    let labels = LABELS.get_or_init(|| {
        (1..=512)
            .map(|n| SharedString::from(n.to_string()))
            .collect()
    });
    if let Some(label) = labels.get(index) {
        label.clone()
    } else {
        index
            .checked_add(1)
            .map(|n| n.to_string())
            .unwrap_or_default()
            .into()
    }
}

#[allow(clippy::too_many_arguments)]
fn song_action_button(
    id: (&'static str, usize),
    slot_width: f32,
    icon_path: &'static str,
    icon_size: f32,
    glyph_color: Rgba,
    hover_bg: Rgba,
    active_bg: Rgba,
    enabled: bool,
    tooltip: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let mut btn = div()
        .id(id)
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(build_tooltip(tooltip))
        .on_click(on_click)
        .child(icon(icon_path).size(px(icon_size)).text_color(glyph_color));

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(active_bg));
    } else {
        btn = btn.opacity(0.3).cursor_default();
    }

    div()
        .w(px(slot_width))
        .h(px(34.0))
        .flex()
        .items_center()
        .justify_center()
        .child(btn)
}

#[derive(Clone)]
pub struct TableItem<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    context_menu_context: T::ContextMenuContext,
    data: Option<Vec<Option<SharedString>>>,
    columns: Arc<IndexMap<C, f32, FxBuildHasher>>,
    on_select: Option<OnSelectHandler<T, C>>,
    table_id: T::Identifier,
    row: Option<Arc<T>>,
    id: Option<ElementId>,
    image_path: Option<SharedString>,
    is_available: bool,
    /// 预先构建一次；`on_drag` 每帧按值取走载荷，所以 render 里克隆这份而不是重跑
    /// `get_drag_data`。
    drag_data: Option<TableDragData>,
    row_index: usize,
    is_song_layout: bool,
    song_compact: bool,
    song_display: Option<SongRowDisplay>,
    song_action_labels: Option<SongActionLabels>,
    song_is_liked: Option<i64>,
    song_is_current: bool,
    song_is_selected: bool,
    song_list_focused: bool,
    song_is_hovered: bool,
    selection: Option<Entity<TrackSelectionState<T::Identifier>>>,
    items_snapshot: Option<Arc<Vec<T::Identifier>>>,
    table_focus_handle: Option<FocusHandle>,
}

impl<T, C> HasLikedState for TableItem<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    fn is_liked(&self) -> Option<i64> {
        self.song_is_liked
    }

    fn set_liked(&mut self, item_id: Option<i64>) {
        self.song_is_liked = item_id;
    }
}

impl<T, C> TableItem<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    pub(super) fn new(
        cx: &mut App,
        id: T::Identifier,
        columns: &Entity<Arc<IndexMap<C, f32, FxBuildHasher>>>,
        on_select: Option<OnSelectHandler<T, C>>,
        context_menu_context: T::ContextMenuContext,
        song_state: Option<SongItemState<T, C>>,
    ) -> Entity<Self> {
        let table_id = id.clone();
        let row = T::get_row(cx, id).ok().flatten();

        let id = row.as_ref().map(|row| row.get_element_id().into());

        let columns_read = columns.read(cx).clone();

        let data = row
            .clone()
            .map(|row| Self::snapshot_cells(&row, &columns_read, cx));

        let image_path = row.as_ref().and_then(|row| row.get_image_path());
        let is_available = row.as_ref().is_some_and(|row| row.is_available(cx));
        let drag_data = row.as_ref().and_then(|row| row.get_drag_data());

        let (
            row_index,
            is_song_layout,
            song_compact,
            song_display,
            song_action_labels,
            song_is_liked,
            song_is_current,
            song_is_selected,
            song_list_focused,
            selection,
            items_snapshot,
            list_focused,
            table_focus_handle,
        ) = if let Some(state) = song_state {
            let display = row.as_ref().and_then(|row| row.song_row_display(cx));
            let labels = T::song_action_labels();
            let liked = display
                .as_ref()
                .and_then(|d| d.track_id)
                .and_then(|tid| is_song_liked(cx, tid));
            let current = row.as_ref().is_some_and(|row| {
                cx.global::<PlaybackInfo>()
                    .current_track
                    .read(cx)
                    .as_ref()
                    .is_some_and(|cur| row.song_matches_current_track(cur))
            });
            let selected = state.selection.read(cx).contains(&table_id);
            let focused = *state.list_focused.read(cx);
            (
                state.row_index,
                true,
                state.compact,
                display,
                labels,
                liked,
                current,
                selected,
                focused,
                Some(state.selection),
                Some(state.items),
                Some(state.list_focused),
                Some(state.table_focus_handle),
            )
        } else {
            (
                0, false, false, None, None, None, false, false, false, None, None, None, None,
            )
        };

        cx.new(|cx| {
            cx.observe(columns, |this: &mut TableItem<T, C>, m, cx| {
                // 列宽通知（拖拽）远多于结构变化；get_column 取值只依赖列
                // 身份，仅结构变化（hide/show/reorder）才重快照单元格，
                // 镜像 Table 侧观察者的 structural 判定
                let new = m.read(cx).clone();
                let structural = new.len() != this.columns.len()
                    || new.keys().zip(this.columns.keys()).any(|(a, b)| a != b);

                this.columns = new;

                if structural {
                    this.data = this
                        .row
                        .clone()
                        .map(|row| Self::snapshot_cells(&row, &this.columns, cx));
                }

                cx.notify();
            })
            .detach();

            if is_song_layout {
                if song_display.as_ref().and_then(|d| d.track_id).is_some() {
                    subscribe_liked_updates(cx, |this: &Self| {
                        this.song_display.as_ref().and_then(|d| d.track_id)
                    });
                }

                let current_track = cx.global::<PlaybackInfo>().current_track.clone();
                cx.observe(&current_track, |this: &mut TableItem<T, C>, model, cx| {
                    let now_current = this.row.as_ref().is_some_and(|row| {
                        model
                            .read(cx)
                            .as_ref()
                            .is_some_and(|cur| row.song_matches_current_track(cur))
                    });
                    if now_current != this.song_is_current {
                        this.song_is_current = now_current;
                        cx.notify();
                    }
                })
                .detach();

                if let Some(selection_entity) = selection.as_ref() {
                    cx.observe(selection_entity, |this: &mut TableItem<T, C>, model, cx| {
                        let now_selected = model.read(cx).contains(&this.table_id);
                        if now_selected != this.song_is_selected {
                            this.song_is_selected = now_selected;
                            cx.notify();
                        }
                    })
                    .detach();
                }

                if let Some(focused_entity) = list_focused.as_ref() {
                    cx.observe(focused_entity, |this: &mut TableItem<T, C>, model, cx| {
                        let now_focused = *model.read(cx);
                        if now_focused != this.song_list_focused {
                            this.song_list_focused = now_focused;
                            if this.song_is_selected {
                                cx.notify();
                            }
                        }
                    })
                    .detach();
                }
            }

            Self {
                context_menu_context,
                data,
                image_path,
                columns: columns_read,
                on_select,
                table_id,
                id,
                row,
                is_available,
                drag_data,
                row_index,
                is_song_layout,
                song_compact,
                song_display,
                song_action_labels,
                song_is_liked,
                song_is_current,
                song_is_selected,
                song_list_focused,
                song_is_hovered: false,
                selection,
                items_snapshot,
                table_focus_handle,
            }
        })
    }

    /// 按列顺序快照 `row` 在可见列上的单元格值。列集变化时重算（见 `new` 里的观察者）。
    fn snapshot_cells(
        row: &Arc<T>,
        columns: &IndexMap<C, f32, FxBuildHasher>,
        cx: &mut App,
    ) -> Vec<Option<SharedString>> {
        columns
            .keys()
            .map(|column| row.get_column(cx, *column))
            .collect()
    }

    fn render_song_row(
        &self,
        layout: SongRowLayoutMetrics,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let Some(display) = self.song_display.as_ref() else {
            return div().w_full().h(px(layout.row_height)).into_any_element();
        };

        let row_data = self.row.clone();
        let is_available = self.is_available;
        let is_hovered = self.song_is_hovered;
        let is_selected = self.song_is_selected;
        let is_current = self.song_is_current;
        let is_liked = self.song_is_liked.is_some();
        let show_actions = is_hovered || is_selected;
        let context_menu: Option<ContextMenuBuilder> = self.row.as_ref().and_then(|row| {
            let single_builder = T::get_context_menu_shared(
                row,
                window,
                cx,
                &self.context_menu_context,
                GridContext::Table,
                is_available,
            );
            let selection = self.selection.clone();
            let items_snapshot = self.items_snapshot.clone();
            let table_id = self.table_id.clone();
            let menu_ctx = self.context_menu_context.clone();
            single_builder.map(|single| {
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    if let (Some(selection), Some(items)) =
                        (selection.as_ref(), items_snapshot.as_ref())
                    {
                        let ordered_selected: Option<Vec<T::Identifier>> = {
                            let sel = selection.read(cx);
                            if sel.len() > 1 && sel.contains(&table_id) {
                                Some(
                                    sel.selected_in_order(items.as_slice())
                                        .into_iter()
                                        .cloned()
                                        .collect(),
                                )
                            } else {
                                None
                            }
                        };
                        if let Some(ordered_selected) = ordered_selected
                            && ordered_selected.len() > 1
                            && let Some(multi) = T::get_multi_context_menu(
                                &ordered_selected,
                                window,
                                cx,
                                &menu_ctx,
                                GridContext::Table,
                            )
                        {
                            return multi(window, cx);
                        }
                    }
                    single(window, cx)
                }) as ContextMenuBuilder
            })
        });
        let theme = crate::canvas_background::theme(cx);
        let drag_data = if is_available {
            self.drag_data.clone()
        } else {
            None
        };

        let row_bg = if is_selected {
            Some(theme.queue_item_selected)
        } else if is_current {
            Some(theme.queue_item_current)
        } else if is_hovered {
            Some(theme.nav_button_hover)
        } else {
            None
        };
        let border_color = if is_selected && self.song_list_focused {
            theme.text_link
        } else if is_selected {
            theme.nav_button_active_border
        } else {
            Rgba::new(0.0, 0.0, 0.0, 0.0)
        };
        let number_color = if is_current {
            theme.liked_song
        } else {
            theme.text_secondary
        };
        let hover_bg = theme.nav_button_hover;
        let active_bg = theme.nav_button_active;
        let secondary_color = theme.text_secondary;
        let liked_color = theme.liked_song;
        let primary_color = theme.text;
        let placeholder_color = theme.text_disabled;
        let cover_bg = theme.album_art_background;
        let action_slot_width = layout.action_width / 3.0;
        let action_icon_size = if layout.compact { 16.0 } else { 18.0 };
        let cover_icon_size = if layout.compact { 14.0 } else { 16.0 };

        let labels = self.song_action_labels.as_ref();
        let play_tip = labels.map(|l| l.play_now.clone()).unwrap_or_default();
        let download_tip = labels
            .map(|l| l.download_local_disabled.clone())
            .unwrap_or_default();
        let like_tip = labels
            .map(|l| {
                if is_liked {
                    l.unlike.clone()
                } else {
                    l.like.clone()
                }
            })
            .unwrap_or_default();
        let play_next_tip = labels.map(|l| l.play_next.clone()).unwrap_or_default();

        let mut row = div()
            .id(self.id.clone().unwrap_or("bad".into()))
            .w_full()
            .h(px(layout.row_height))
            .flex()
            .items_center()
            .rounded(px(layout.row_radius))
            .border_1()
            .border_color(border_color)
            .when_some(row_bg, |this, bg| this.bg(bg))
            .when(!is_available, |this| this.opacity(0.5))
            .when(is_available, |this| this.cursor_pointer())
            .when(!is_available, |this| this.cursor_default())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.song_is_hovered != *hovered {
                    this.song_is_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, {
                let selection = self.selection.clone();
                let table_focus_handle = self.table_focus_handle.clone();
                let table_id = self.table_id.clone();
                move |_, window, cx| {
                    if let Some(selection) = selection.as_ref() {
                        selection.update(cx, |sel, cx| {
                            if sel.right_click(table_id.clone()) {
                                cx.notify();
                            }
                        });
                    }
                    if let Some(focus_handle) = table_focus_handle.as_ref() {
                        focus_handle.focus(window, cx);
                    }
                }
            })
            .on_click({
                let row = row_data.clone();
                let on_select = self.on_select.clone();
                let selection = self.selection.clone();
                let items_snapshot = self.items_snapshot.clone();
                let table_focus_handle = self.table_focus_handle.clone();
                let table_id = self.table_id.clone();
                move |ev: &ClickEvent, window, cx| {
                    let mods = ev.modifiers();
                    let ctrl = is_primary_modifier(mods.control, mods.platform);
                    let shift = mods.shift;
                    if let Some(selection) = selection.as_ref() {
                        let ordered: &[T::Identifier] =
                            items_snapshot.as_deref().map_or(&[], Vec::as_slice);
                        selection.update(cx, |sel, cx| {
                            if sel.click(table_id.clone(), ctrl, shift, ordered) {
                                cx.notify();
                            }
                        });
                    }
                    if let Some(focus_handle) = table_focus_handle.as_ref() {
                        focus_handle.focus(window, cx);
                    }
                    if should_activate_double_click(ev.click_count(), ctrl, shift)
                        && T::should_play_song_on_click(ev.click_count(), is_available)
                        && let Some(on_select) = on_select.as_ref()
                        && let Some(row) = row.as_ref()
                    {
                        let id = row.get_table_id();
                        on_select(cx, &id);
                    }
                }
            })
            .on_aux_click({
                let row = row_data.clone();
                move |ev, window, cx| {
                    if is_available
                        && let Some(row_data) = row.as_ref()
                        && ev.is_middle_click()
                    {
                        row_data.handle_middle_mouse(window, cx, GridContext::Table);
                    }
                }
            });

        row = with_drag_handlers(row, drag_data);

        // Leading `#` ordinal that swaps to an independent play button on hover.
        let number_slot = div()
            .w(px(layout.number_width))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(if is_hovered {
                let row_for_play = row_data.clone();
                let on_select = self.on_select.clone();
                let selection = self.selection.clone();
                let table_focus_handle = self.table_focus_handle.clone();
                let table_id = self.table_id.clone();
                let mut play_btn = div()
                    .id(("song-row-play", self.row_index))
                    .w(px(26.0))
                    .h(px(26.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(build_tooltip(play_tip))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        if let Some(selection) = selection.as_ref() {
                            selection.update(cx, |sel, cx| {
                                if sel.select_single(table_id.clone()) {
                                    cx.notify();
                                }
                            });
                        }
                        if let Some(focus_handle) = table_focus_handle.as_ref() {
                            focus_handle.focus(window, cx);
                        }
                        if is_available
                            && let Some(on_select) = on_select.as_ref()
                            && let Some(row) = row_for_play.as_ref()
                        {
                            let id = row.get_table_id();
                            on_select(cx, &id);
                        }
                    })
                    .child(icon(PLAY).size(px(16.0)).text_color(primary_color));
                if is_available {
                    play_btn = play_btn
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(move |s| s.bg(active_bg));
                } else {
                    play_btn = play_btn.opacity(0.35).cursor_default();
                }
                play_btn.into_any_element()
            } else {
                div()
                    .text_size(px(layout.number_font_size))
                    .text_color(number_color)
                    .child(song_ordinal_label(self.row_index))
                    .into_any_element()
            });

        // Cover thumbnail with underlying placeholder icon (missing DB covers decode to transparent 1x1).
        let cover_slot = div()
            .w(px(layout.cover_gap_left
                + layout.cover_size
                + layout.title_gap_left))
            .pl(px(layout.cover_gap_left))
            .pr(px(layout.title_gap_left))
            .flex_shrink_0()
            .flex()
            .items_center()
            .child(
                div()
                    .relative()
                    .w(px(layout.cover_size))
                    .h(px(layout.cover_size))
                    .rounded(px(layout.cover_radius))
                    .overflow_hidden()
                    .child(
                        // Inset placeholder by 1px so loaded artwork never blends
                        // over an opaque light edge along the rounded SDF boundary.
                        div()
                            .absolute()
                            .inset(px(1.0))
                            .rounded(px((layout.cover_radius - 1.0).max(0.0)))
                            .bg(cover_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                icon(MUSIC)
                                    .size(px(cover_icon_size))
                                    .text_color(placeholder_color),
                            ),
                    )
                    .when_some(self.image_path.clone(), |this, image| {
                        this.child(
                            img(image)
                                .absolute()
                                .inset_0()
                                .w(px(layout.cover_size))
                                .h(px(layout.cover_size))
                                .rounded(px(layout.cover_radius))
                                .object_fit(ObjectFit::Cover),
                        )
                    }),
            );

        row = row.child(number_slot).child(cover_slot);

        let subtitle = if layout.compact {
            display.subtitle_compact.clone()
        } else {
            display.subtitle_normal.clone()
        };

        if let Some(data) = self.data.as_ref() {
            for (i, column_data) in data.iter().enumerate() {
                let Some((column, width)) = self.columns.get_index(i) else {
                    continue;
                };

                if T::is_song_album_column(*column) && layout.compact {
                    continue;
                }

                if T::is_song_primary_column(*column) {
                    let track_id = display.track_id;
                    let row_for_next = row_data.clone();
                    let download_enabled = !display.is_local && display.can_download;
                    let like_enabled = is_available && track_id.is_some();
                    let play_next_enabled = is_available;

                    row = row
                        .child(
                            div()
                                .flex_grow(width.max(1.0))
                                .flex_basis(px(0.0))
                                .min_w(px(36.0))
                                .pr(px(8.0))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .text_size(px(layout.title_font_size))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(primary_color)
                                        .overflow_x_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(display.title.clone()),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .text_size(px(layout.subtitle_font_size))
                                        .text_color(secondary_color)
                                        .overflow_x_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(subtitle.clone()),
                                ),
                        )
                        // Reserved geometry prevents column jitter when hover actions appear.
                        .child(
                            div()
                                .w(px(layout.action_width))
                                .h(px(34.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(show_actions, |this| {
                                    this.child(song_action_button(
                                        ("song-row-download", self.row_index),
                                        action_slot_width,
                                        DOWNLOAD,
                                        action_icon_size,
                                        secondary_color,
                                        hover_bg,
                                        active_bg,
                                        download_enabled,
                                        download_tip.clone(),
                                        |_, _, cx| {
                                            cx.stop_propagation();
                                        },
                                    ))
                                    .child(song_action_button(
                                        ("song-row-like", self.row_index),
                                        action_slot_width,
                                        if is_liked { HEART_FILLED } else { HEART },
                                        action_icon_size,
                                        if is_liked {
                                            liked_color
                                        } else {
                                            secondary_color
                                        },
                                        hover_bg,
                                        active_bg,
                                        like_enabled,
                                        like_tip.clone(),
                                        cx.listener(move |_, _, _, cx| {
                                            cx.stop_propagation();
                                            if like_enabled && let Some(tid) = track_id {
                                                toggle_like(tid, cx.entity(), cx);
                                            }
                                        }),
                                    ))
                                    .child(
                                        song_action_button(
                                            ("song-row-play-next", self.row_index),
                                            action_slot_width,
                                            PLAYLIST_ADD,
                                            action_icon_size,
                                            secondary_color,
                                            hover_bg,
                                            active_bg,
                                            play_next_enabled,
                                            play_next_tip.clone(),
                                            move |_, _, cx| {
                                                cx.stop_propagation();
                                                if play_next_enabled
                                                    && let Some(row) = row_for_next.as_ref()
                                                {
                                                    row.song_play_next(cx);
                                                }
                                            },
                                        ),
                                    )
                                }),
                        );
                } else if T::is_song_album_column(*column) {
                    row = row.child(
                        div()
                            .flex_grow(width.max(1.0))
                            .flex_basis(px(0.0))
                            .min_w(px(layout.album_min_width))
                            .px(px(8.0))
                            .text_size(px(layout.album_font_size))
                            .text_color(secondary_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(display.album.clone()),
                    );
                } else if T::is_song_duration_column(*column) {
                    let duration_width = T::song_duration_column_width(*width, &layout);
                    row = row.child(
                        div()
                            .w(px(duration_width))
                            .min_w(px(duration_width))
                            .flex_shrink_0()
                            .pl(px(layout.time_pad_left))
                            .pr(px(layout.right_pad))
                            .overflow_hidden()
                            .text_size(px(layout.time_font_size))
                            .text_color(secondary_color)
                            .text_align(TextAlign::Right)
                            .whitespace_nowrap()
                            .child(display.duration.clone()),
                    );
                } else {
                    row = row.child(
                        div()
                            .flex_grow(width.max(1.0))
                            .flex_basis(px(0.0))
                            .min_w(px(MIN_COLUMN_WIDTH))
                            .px(px(8.0))
                            .when(T::column_monospace(*column), |div| {
                                div.font_family("Roboto Mono")
                            })
                            .text_sm()
                            .text_color(secondary_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when_some(column_data.as_ref(), |div, string| {
                                div.child(string.clone())
                            }),
                    );
                }
            }
        }

        wrap_with_context_menu(
            self.id.clone().unwrap_or("bad-context".into()),
            row,
            context_menu,
            false,
        )
    }
}

impl<T, C> Render for TableItem<T, C>
where
    T: TableData<C> + 'static,
    C: Column + 'static,
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _render = meliora_core::render_tally::tally_render(
            meliora_core::render_tally::RenderedView::TableItem,
        );
        if self.is_song_layout
            && let Some(layout) = T::song_row_layout(self.song_compact)
        {
            return self.render_song_row(layout, window, cx);
        }

        let row_data = self.row.clone();
        let is_available = self.is_available;
        let context_menu = self.row.as_ref().and_then(|row| {
            // 共享行变体：菜单构建器只持有一份 `Arc` 引用计数，只在菜单打开时才深拷贝整行，
            // 不是每帧
            T::get_context_menu_shared(
                row,
                window,
                cx,
                &self.context_menu_context,
                GridContext::Table,
                is_available,
            )
        });
        let theme = crate::canvas_background::theme(cx);
        let drag_data = if is_available {
            self.drag_data.clone()
        } else {
            None
        };

        let row = div()
            .w_full()
            .flex()
            .id(self.id.clone().unwrap_or("bad".into()));

        let mut row =
            apply_row_selection(row, self.on_select.clone(), row_data, is_available, theme);

        row = with_drag_handlers(row, drag_data);

        if T::has_images() {
            row = row.child(
                div()
                    .w(px(TABLE_IMAGE_COLUMN_WIDTH))
                    .h(px(ROW_HEIGHT))
                    .text_sm()
                    .pl(px(11.0))
                    .flex_shrink_0()
                    .text_ellipsis()
                    //.border_r_1()
                    .border_b_1()
                    .border_color(theme.border_color)
                    .flex()
                    .child(
                        div()
                            .relative()
                            .m_auto()
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(theme.radius_sm))
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .inset(px(1.0))
                                    .rounded(px((theme.radius_sm - 1.0).max(0.0)))
                                    .bg(theme.album_art_background),
                            )
                            .when_some(self.image_path.clone(), |div, image| {
                                div.child(
                                    img(image)
                                        .absolute()
                                        .inset_0()
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(theme.radius_sm))
                                        .object_fit(ObjectFit::Cover),
                                )
                            }),
                    ),
            );
        }

        if let Some(data) = self.data.as_ref() {
            for (i, column_data) in data.iter().enumerate() {
                // 列可能在数据快照与本次渲染之间变少；跳过过期列，
                // 而不是让这一帧 panic
                let Some((column, width)) = self.columns.get_index(i) else {
                    continue;
                };
                row = row.child(
                    div()
                        // 流动列，与表头的 grow 权重一致
                        .flex_grow(width.max(1.0))
                        .flex_basis(px(0.0))
                        .min_w(px(MIN_COLUMN_WIDTH))
                        .h(px(ROW_HEIGHT))
                        .px(px(12.0))
                        .py(px(6.0))
                        .when(!T::has_images() && i == 0, |div| div.pl(px(17.0)))
                        .when(T::column_monospace(*column), |div| {
                            div.font_family("Roboto Mono")
                        })
                        .text_sm()
                        .overflow_hidden()
                        .text_ellipsis()
                        .border_b_1()
                        .border_color(theme.border_color)
                        .when_some(column_data.as_ref(), |div, string| {
                            div.child(string.clone())
                        }),
                );
            }
        }

        // 表格行保持自身宽度：context 元素不带尺寸，overlay 包装是 w_full
        wrap_with_context_menu(
            self.id.clone().unwrap_or("bad-context".into()),
            row,
            context_menu,
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::alloc_guard::count_allocations;

    #[core::prelude::v1::test]
    fn table_item_cell_borrow_avoids_unnecessary_option_allocation() {
        let sample_cells: Vec<Option<SharedString>> = (0..5)
            .map(|i| {
                if i % 2 == 0 {
                    Some(SharedString::from(format!("Cell {i}")))
                } else {
                    None
                }
            })
            .collect();

        // 验证对 Option<&SharedString> 的借用不会产生新的堆分配
        let (_, allocs) = count_allocations(|| {
            let mut total_len = 0usize;
            for _ in 0..100 {
                for cell in &sample_cells {
                    if let Some(s) = cell.as_ref() {
                        total_len += s.len();
                    }
                }
            }
            total_len
        });

        assert_eq!(allocs, 0, "单元格借用访问必须为 0 次堆分配");
    }
}
