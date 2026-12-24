use gpui::{prelude::FluentBuilder, *};

use crate::ui::{
    components::{
        icons::{GRID, GRID_INACTIVE, LIST, LIST_INACTIVE},
        nav_button::{NavButton, nav_button},
        table::table_data::TableData,
        table::{Table, TableViewMode},
        tooltip::build_tooltip,
    },
    library::{artist_view::listenfree_grid_geometry as artwork_layout, view_header::view_header},
    library_table::listenfree_song_layout,
    theme::Theme,
};

use cntp_i18n::{tr, trn};

pub struct TableViewHeader<T, C>
where
    T: TableData<C> + 'static,
    C: crate::ui::components::table::table_data::Column + 'static,
{
    table: Entity<Table<T, C>>,
    cached_count: (Option<usize>, SharedString),
}

impl<T, C> TableViewHeader<T, C>
where
    T: TableData<C> + 'static,
    C: crate::ui::components::table::table_data::Column + 'static,
{
    pub fn new(cx: &mut App, table: Entity<Table<T, C>>) -> Entity<Self> {
        cx.new(|cx| {
            if T::song_row_layout(false).is_some() || T::fixed_grid_layout().is_some() {
                cx.observe(&table, |_, _, cx| {
                    cx.notify();
                })
                .detach();
            }

            if T::get_table_key()=="albums" {
                let settings=cx.global::<meliora_settings::SettingsGlobal>().model.clone();
                cx.observe(&settings,|_,_,cx|cx.notify()).detach();
            }
            Self {
                table,
                cached_count: (None, SharedString::default()),
            }
        })
    }

    /// 列表/网格视图模式的一个切换按钮。两个按钮共用这个形状，只在元素 id、目标模式、
    /// 激活状态（它同时决定图标与按下样式）和 tooltip 文案上不同。
    #[allow(clippy::too_many_arguments)]
    fn view_mode_button(
        theme: &Theme,
        table: &Entity<Table<T, C>>,
        id: &'static str,
        mode: TableViewMode,
        active: bool,
        active_icon: &'static str,
        inactive_icon: &'static str,
        tooltip: impl Into<SharedString>,
    ) -> NavButton {
        let table = table.clone();
        nav_button(id, if active { active_icon } else { inactive_icon })
            .rounded_full()
            .on_click(move |_, _, cx| {
                table.update(cx, |t, cx| {
                    t.set_view_mode(mode, cx);
                });
            })
            .when(active, |this| {
                this.bg(theme.nav_button_active)
                    .border_color(theme.nav_button_active_border)
            })
            .tooltip(build_tooltip(tooltip))
    }
}

impl<T, C> Render for TableViewHeader<T, C>
where
    T: TableData<C> + 'static,
    C: crate::ui::components::table::table_data::Column + 'static,
{
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if T::song_row_layout(false).is_some() {
            let count = self.table.read(cx).row_count();
            if self.cached_count.0 != count {
                let label = count
                    .map(|n| {
                        trn!(
                            "SONGS_COUNT",
                            "{{count}} song",
                            "{{count}} songs",
                            count = n as i64
                        )
                        .into()
                    })
                    .unwrap_or_default();
                self.cached_count = (count, label);
            }
            let count_label = self.cached_count.1.clone();
            let theme = meliora_ui_core::canvas_background::theme(cx);

            return div()
                .w_full()
                .pt(px(listenfree_song_layout::PAGE_HEADER_TOP_PADDING))
                .pb(px(listenfree_song_layout::PAGE_HEADER_BOTTOM_PADDING))
                .px(px(listenfree_song_layout::PAGE_TITLE_LEFT_PAD_EXTRA))
                .flex()
                .items_end()
                .child(
                    div()
                        .text_size(px(listenfree_song_layout::PAGE_TITLE_FONT_SIZE))
                        .line_height(px(30.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(Table::<T, C>::get_table_name()),
                )
                .when(count.is_some(), |this| {
                    this.child(
                        div()
                            .ml(px(listenfree_song_layout::PAGE_COUNT_GAP))
                            .pb(px(3.0))
                            .text_size(px(listenfree_song_layout::PAGE_COUNT_FONT_SIZE))
                            .text_color(theme.text_secondary)
                            .whitespace_nowrap()
                            .child(count_label),
                    )
                })
                .into_any_element();
        }

        let count = self.table.read(cx).row_count();
        let theme = meliora_ui_core::canvas_background::theme(cx);

        let table_ref = self.table.clone();
        let is_album = Table::<T,C>::get_table_key() == "albums";
        let right = if is_album {
            let s=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx);
            if s.interface.album_layout==meliora_settings::interface::AlbumLayout::Flow {
                Some(div().text_size(px(12.)).text_color(theme.text_secondary).child(if s.interface.language.starts_with("zh") {"轮转待接入，暂用网格"} else {"Cover flow unavailable; showing grid"}))
            } else {None}
        } else if T::supports_grid_view() {
            let view_mode = table_ref.read(cx).get_view_mode(cx);
            let is_grid = view_mode == TableViewMode::Grid;

            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p(px(2.0))
                    .rounded_full()
                    .bg(theme.background_secondary)
                    .border_1()
                    .border_color(theme.border_color)
                    .child(Self::view_mode_button(
                        theme,
                        &table_ref,
                        "list_toggle",
                        TableViewMode::List,
                        !is_grid,
                        LIST,
                        LIST_INACTIVE,
                        tr!("LIST_VIEW", "List View"),
                    ))
                    .child(Self::view_mode_button(
                        theme,
                        &table_ref,
                        "grid_toggle",
                        TableViewMode::Grid,
                        is_grid,
                        GRID,
                        GRID_INACTIVE,
                        tr!("GRID_VIEW", "Grid View"),
                    )),
            )
        } else {
            None
        };

        // Fixed album grid follows original LibraryPage's header and y=100 grid start.
        // The existing mode switch stays available until cover-flow/mosaic settings migrate.
        if T::fixed_grid_layout().is_some()
            && table_ref.read(cx).get_view_mode(cx) == TableViewMode::Grid
        {
            let count_label = count.map(|n| {
                trn!(
                    "ARTIST_GRID_ALBUMS",
                    "{{count}} album",
                    "{{count}} albums",
                    count = n as i64
                )
            });
            return div()
                .relative()
                .w_full()
                .h(px(artwork_layout::GRID_Y))
                .flex_shrink_0()
                .child(
                    div()
                        .absolute()
                        .left(px(artwork_layout::HEADER_TITLE_X))
                        .top(px(artwork_layout::HEADER_TITLE_Y))
                        .text_size(px(artwork_layout::HEADER_TITLE_FONT_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(Table::<T, C>::get_table_name()),
                )
                .when_some(count_label, |this, label| {
                    this.child(
                        div()
                            .absolute()
                            .left(px(artwork_layout::HEADER_TITLE_X))
                            .top(px(artwork_layout::header_subtitle_y(32.0)))
                            .text_size(px(artwork_layout::HEADER_SUBTITLE_FONT_SIZE))
                            .text_color(theme.text_secondary)
                            .child(label),
                    )
                })
                .when_some(right, |this, controls| {
                    this.child(
                        div()
                            .absolute()
                            .right(px(24.0))
                            .top(px(18.0))
                            .child(controls),
                    )
                })
                .into_any_element();
        }

        // 视图模式切换挂在共享的页面头部上，让每个顶层视图的头部在观感上完全一致。
        view_header(Table::<T, C>::get_table_name())
            .when_some(right, |h, right| h.right(right))
            .into_any_element()
    }
}
