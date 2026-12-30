use cntp_i18n::tr;
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, deferred, div,
    prelude::FluentBuilder, px,
};
#[cfg(feature = "kugou")]
use gpui::{ClickEvent, Div, Stateful};
use std::time::Instant;

#[cfg(feature = "kugou")]
use crate::ui::components::icons::KUGOU;
use crate::ui::components::icons::icon;
use crate::ui::components::icons::{
    LISTENFREE_NAV_ALBUMS, LISTENFREE_NAV_ARTISTS, LISTENFREE_NAV_DISCOVER,
    LISTENFREE_NAV_FAVORITES, LISTENFREE_NAV_PLAYLISTS, LISTENFREE_NAV_RADIO,
    LISTENFREE_NAV_SONGS,
};
#[cfg(target_os = "macos")]
use crate::ui::components::icons::LISTENFREE_SIDEBAR;
use crate::ui::components::tooltip::build_tooltip;
#[cfg(feature = "kugou")]
use crate::ui::design::ICON_SM;
use crate::ui::storage::DEFAULT_SIDEBAR_WIDTH;
use crate::ui::util::{reduced_motion_enabled, two_column_enabled};
use crate::ui::{
    components::sidebar::sidebar,
    library::{NavigationHistory, ViewSwitchMessage, sidebar::queue_list::SidebarQueueList},
    models::Models,
    theme::Theme,
};
#[cfg(feature = "kugou")]
use meliora_core::kugou::shared_client;

pub(crate) mod listenfree_navigation;
mod queue_list;

use listenfree_navigation::{
    PRIMARY_NAV_ORDER, PrimaryNavKey, SIDEBAR_COLLAPSED_PILL_HEIGHT, SIDEBAR_COLLAPSED_PILL_WIDTH,
    SIDEBAR_COLLAPSED_INNER_WIDTH, SIDEBAR_CONTENT_MARGIN, SIDEBAR_DISABLED_OPACITY,
    SIDEBAR_ICON_LEFT, SIDEBAR_ICON_SIZE, SIDEBAR_ITEM_GAP, SIDEBAR_ITEM_HEIGHT,
    SIDEBAR_ITEM_RADIUS, SIDEBAR_LABEL_GAP, SIDEBAR_LIST_SPACER_HEIGHT, SIDEBAR_SECTION_HEIGHT,
    compute_sidebar_target_width, compute_sidebar_visuals, compute_tween_duration_ms,
    interpolate_sidebar_width, primary_nav_enabled, resolve_initial_sidebar_width,
};

/// Single definition point for `EXPAND_SIDEBAR`, shared by `header.rs` and macOS `sidebar.rs`.
pub(crate) fn expand_sidebar_label() -> SharedString {
    tr!("EXPAND_SIDEBAR", "Expand Sidebar").into()
}

/// Single definition point for `COLLAPSE_SIDEBAR`, shared by `header.rs` and macOS `sidebar.rs`.
pub(crate) fn collapse_sidebar_label() -> SharedString {
    tr!("COLLAPSE_SIDEBAR", "Collapse Sidebar").into()
}

/// Auxiliary section header matching ListenFree `AppShell.qml` (`SectionLabel`):
/// fixed left-anchored text crossfades cleanly into a fixed `30×2px` capsule
/// centered in the 44px collapsed inner band so neither shifts horizontally.
fn section_label(
    label: impl Into<SharedString>,
    _show_collapsed_pill: bool,
    label_opacity: f32,
    theme: &Theme,
) -> impl IntoElement {
    let label = label.into();
    let pill_left = (SIDEBAR_COLLAPSED_INNER_WIDTH - SIDEBAR_COLLAPSED_PILL_WIDTH) / 2.0;
    let pill_opacity = 0.82 * (1.0 - label_opacity);
    div()
        .relative()
        .w_full()
        .h(px(SIDEBAR_SECTION_HEIGHT))
        .flex_shrink_0()
        .overflow_hidden()
        .when(pill_opacity > 0.01, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(pill_left))
                    .top(px((SIDEBAR_SECTION_HEIGHT - SIDEBAR_COLLAPSED_PILL_HEIGHT) / 2.0))
                    .w(px(SIDEBAR_COLLAPSED_PILL_WIDTH))
                    .h(px(SIDEBAR_COLLAPSED_PILL_HEIGHT))
                    .rounded_full()
                    .bg(theme.text_secondary)
                    .opacity(pill_opacity),
            )
        })
        .when(label_opacity > 0.01, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(SIDEBAR_ICON_LEFT))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_secondary)
                    .opacity(0.82 * label_opacity)
                    .whitespace_nowrap()
                    .child(label),
            )
        })
}

/// SIDEBAR_LOGIN 的唯一定义点：酷狗账号药丸使用，避免 i18n 重复定义。
#[cfg(feature = "kugou")]
fn login_label() -> SharedString {
    tr!("SIDEBAR_LOGIN", "Log In").into()
}

/// 在线音源账号入口。展开时是「品牌图标 + 昵称/登录」药丸——折叠时退化为圆钮。
#[cfg(feature = "kugou")]
#[allow(clippy::too_many_arguments)]
fn account_pill(
    id: &'static str,
    brand_icon: &'static str,
    label: SharedString,
    tooltip_text: SharedString,
    logged_in: bool,
    collapsed: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let tint = if logged_in {
        theme.text
    } else {
        theme.text_secondary
    };

    let pill = div()
        .id(id)
        .h(px(34.0))
        .rounded_full()
        .border_1()
        // load-bearing color，同 sidebar_item：不设边框色 hover 就不生效
        .border_color(theme.background_primary)
        .bg(theme.background_primary)
        .cursor_pointer()
        .flex()
        .items_center()
        .overflow_hidden()
        .hover(|this| this.bg(theme.nav_button_hover))
        .active(|this| this.bg(theme.nav_button_active))
        .tooltip(build_tooltip(tooltip_text))
        .on_click(on_click);

    if collapsed {
        pill.size(px(36.0))
            .justify_center()
            .child(icon(brand_icon).size(ICON_SM).text_color(tint))
    } else {
        pill.w_full()
            .px(px(11.0))
            .gap(px(8.0))
            .child(
                icon(brand_icon)
                    .size(ICON_SM)
                    .flex_shrink_0()
                    .text_color(tint),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tint)
                    .child(label),
            )
    }
}

/// 挂在侧栏视图上驱动的宽度动画：折叠/展开 `animated_sidebar_width`。
struct WidthTween {
    from: f32,
    to: f32,
    duration_ms: u64,
    started_at: Instant,
}

struct NavEntrySpec {
    id: &'static str,
    icon_path: &'static str,
    label: SharedString,
    tooltip: Option<SharedString>,
    message: Option<ViewSwitchMessage>,
    active: bool,
    enabled: bool,
}

pub struct Sidebar {
    queue_list: Entity<SidebarQueueList>,
    nav_model: Entity<NavigationHistory>,
    last_collapsed: bool,
    width_tween: Option<WidthTween>,
}

impl Sidebar {
    pub fn new(cx: &mut App, nav_model: Entity<NavigationHistory>) -> Entity<Self> {
        cx.new(|cx| {
            cx.observe(&nav_model, |_, _, cx| cx.notify()).detach();
            let s=cx.global::<meliora_settings::SettingsGlobal>().model.clone();
            cx.observe(&s,|_,_,cx|cx.notify()).detach();

            let sidebar_width = cx.global::<Models>().sidebar_width.clone();
            cx.observe(&sidebar_width, |_, _, cx| cx.notify()).detach();

            let sidebar_collapsed = cx.global::<Models>().sidebar_collapsed.clone();
            cx.observe(&sidebar_collapsed, |_, _, cx| cx.notify())
                .detach();

            let animated_sidebar_width = cx.global::<Models>().animated_sidebar_width.clone();
            cx.observe(&animated_sidebar_width, |_, _, cx| cx.notify())
                .detach();

            let settings_open = cx.global::<Models>().settings_open.clone();
            cx.observe(&settings_open, |_, _, cx| cx.notify()).detach();

            let current_w = f32::from(*sidebar_width.read(cx));
            let normalized_w =
                resolve_initial_sidebar_width(current_w, f32::from(DEFAULT_SIDEBAR_WIDTH));
            if (current_w - normalized_w).abs() > 0.01 {
                sidebar_width.update(cx, |v, _| *v = px(normalized_w));
            }
            let initial_collapsed = *sidebar_collapsed.read(cx);
            let initial_animated = compute_sidebar_target_width(initial_collapsed, normalized_w);
            if (f32::from(*animated_sidebar_width.read(cx)) - initial_animated).abs() > 0.01 {
                animated_sidebar_width.update(cx, |v, _| *v = px(initial_animated));
            }

            #[cfg(feature = "kugou")]
            cx.observe_global::<crate::ui::library::KugouAccountEpoch>(
                |_: &mut Self, cx: &mut Context<Self>| cx.notify(),
            )
            .detach();

            let queue_list = SidebarQueueList::new(cx);

            Self {
                queue_list,
                nav_model,
                last_collapsed: initial_collapsed,
                width_tween: None,
            }
        })
    }

    fn nav_entry(
        window: &mut Window,
        cx: &mut Context<Self>,
        show_collapsed_pill: bool,
        label_opacity: f32,
        theme: &Theme,
        spec: NavEntrySpec,
    ) -> impl IntoElement {
        let state_id = (spec.id, 0u32);
        let label_for_tooltip = spec.tooltip.clone().unwrap_or_else(|| spec.label.clone());
        let icon_color = if !spec.enabled {
            theme.text_secondary
        } else {
            theme.text
        };
        let text_color = if !spec.enabled {
            theme.text_secondary
        } else {
            theme.text
        };

        let hairline = px(1.0 / window.scale_factor().max(1.0));
        let mut item = div()
            .id(spec.id)
            .relative()
            .flex()
            .items_center()
            .flex_shrink_0()
            .w_full()
            .h(px(SIDEBAR_ITEM_HEIGHT))
            .rounded(px(SIDEBAR_ITEM_RADIUS))
            .pl(px(SIDEBAR_ICON_LEFT))
            .gap(px(SIDEBAR_LABEL_GAP))
            .overflow_x_hidden()
            .when(spec.active && spec.enabled, |this| {
                this.bg(theme.nav_button_active)
                    .cursor_pointer()
                    .when(show_collapsed_pill, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(SIDEBAR_ITEM_RADIUS))
                                .border(hairline)
                                .border_color(theme.nav_button_active_border),
                        )
                    })
            })
            .when(!spec.active && spec.enabled, |this| {
                this.cursor_pointer()
                    .hover(|el| el.bg(theme.nav_button_hover))
                    .active(|el| el.bg(theme.nav_button_active))
            })
            .when(!spec.enabled, |this| {
                this.opacity(SIDEBAR_DISABLED_OPACITY).cursor_default()
            })
            .child(
                icon(spec.icon_path)
                    .size(px(SIDEBAR_ICON_SIZE))
                    .flex_shrink_0()
                    .text_color(icon_color),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(if spec.active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(text_color)
                    .opacity(label_opacity)
                    .child(spec.label.clone()),
            );

        if let (true, Some(message)) = (spec.enabled, spec.message) {
            item = item.on_click(cx.listener(move |this, _, _, cx| {
                crate::ui::settings::close_settings(cx);
                this.nav_model.update(cx, |_, cx| cx.emit(message));
            }));
        }

        if show_collapsed_pill {
            let hover_state = window.use_keyed_state(state_id, cx, |_, _| false);
            let is_hovered = *hover_state.read(cx);
            let tooltip_text = label_for_tooltip;
            // Popovers use the independent base surface/text pair: the canvas
            // may have projected dark text on a bright custom background.
            let tooltip_theme = cx.global::<Theme>();
            div()
                .relative()
                .w_full()
                .id((spec.id, 1u32))
                .on_hover(move |hover, _, cx| {
                    if *hover_state.read(cx) != *hover {
                        hover_state.write(cx, *hover);
                    }
                })
                .child(item)
                .when(is_hovered, |this| {
                    this.child(deferred(
                        div()
                            .absolute()
                            .left_full()
                            .top(px(4.0))
                            .ml(px(8.0))
                            .backdrop_filter(meliora_ui_core::glass::Material::Popover.filters())
                            .bg(meliora_ui_core::glass::Material::Popover.tint_color(tooltip_theme.elevated_background))
                            .border_1()
                            .border_color(tooltip_theme.elevated_border_color)
                            .rounded(px(tooltip_theme.radius_md))
                            .shadow_md()
                            .px(px(12.0))
                            .py(px(6.0))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tooltip_theme.text)
                            .whitespace_nowrap()
                            .child(tooltip_text),
                    ))
                })
                .into_any_element()
        } else {
            if let Some(tooltip_text) = spec.tooltip {
                item = item.tooltip(build_tooltip(tooltip_text));
            }
            item.into_any_element()
        }
    }

    fn build_primary_spec(
        key: PrimaryNavKey,
        sidebar_view: ViewSwitchMessage,
    ) -> NavEntrySpec {
        let enabled = primary_nav_enabled(key, cfg!(feature = "kugou"));
        match key {
            PrimaryNavKey::Discover => {
                let label: SharedString = tr!("NAV_DISCOVER", "Discover").into();
                #[cfg(feature = "kugou")]
                {
                    NavEntrySpec {
                        id: "nav-discover",
                        icon_path: LISTENFREE_NAV_DISCOVER,
                        label,
                        tooltip: Some(tr!("KUGOU_RANKS", "Rankings").into()),
                        message: Some(ViewSwitchMessage::KugouRanks),
                        active: matches!(sidebar_view, ViewSwitchMessage::KugouRanks),
                        enabled,
                    }
                }
                #[cfg(all(not(feature = "kugou"), feature = "online_sources"))]
                {
                    NavEntrySpec {
                        id: "nav-discover",
                        icon_path: LISTENFREE_NAV_DISCOVER,
                        label,
                        tooltip: None,
                        message: Some(ViewSwitchMessage::OnlineDiscover),
                        active: matches!(sidebar_view, ViewSwitchMessage::OnlineDiscover | ViewSwitchMessage::OnlineSearch | ViewSwitchMessage::OnlineCollection(..)),
                        enabled: true,
                    }
                }
                #[cfg(not(any(feature = "kugou", feature = "online_sources")))]
                {
                    NavEntrySpec {
                        id: "nav-discover",
                        icon_path: LISTENFREE_NAV_DISCOVER,
                        label,
                        tooltip: Some(
                            tr!(
                                "NAV_UNAVAILABLE_DISCOVER",
                                "Discover is not yet connected (requires online source #16)"
                            )
                            .into(),
                        ),
                        message: None,
                        active: false,
                        enabled,
                    }
                }
            }
            PrimaryNavKey::Playlists => {
                let label: SharedString = tr!("NAV_PLAYLISTS", "Playlists").into();
                #[cfg(all(feature="online_sources",not(feature="kugou")))]
                { NavEntrySpec {id:"nav-playlists",icon_path:LISTENFREE_NAV_PLAYLISTS,label,tooltip:None,message:Some(ViewSwitchMessage::OnlinePlaylists),active:matches!(sidebar_view,ViewSwitchMessage::OnlinePlaylists),enabled:true} }
                #[cfg(feature = "kugou")]
                {
                    NavEntrySpec {
                        id: "nav-playlists",
                        icon_path: LISTENFREE_NAV_PLAYLISTS,
                        label,
                        tooltip: Some(tr!("KUGOU_PLAYLISTS", "KuGou Playlists").into()),
                        message: Some(ViewSwitchMessage::KugouPlaylists),
                        active: matches!(sidebar_view, ViewSwitchMessage::KugouPlaylists),
                        enabled,
                    }
                }
                #[cfg(all(not(feature = "kugou"),not(feature = "online_sources")))]
                {
                    NavEntrySpec {
                        id: "nav-playlists",
                        icon_path: LISTENFREE_NAV_PLAYLISTS,
                        label,
                        tooltip: Some(
                            tr!(
                                "NAV_UNAVAILABLE_PLAYLISTS",
                                "Online playlists are not yet connected (#16); local playlists are listed below"
                            )
                            .into(),
                        ),
                        message: None,
                        active: false,
                        enabled,
                    }
                }
            }
            PrimaryNavKey::Radio => {
                let label: SharedString = tr!("NAV_RADIO", "Radio").into();
                #[cfg(feature="online_sources")]
                { NavEntrySpec {
                    id: "nav-radio", icon_path: LISTENFREE_NAV_RADIO, label, tooltip: None,
                    message: Some(ViewSwitchMessage::Radio), active: matches!(sidebar_view,ViewSwitchMessage::Radio), enabled: true,
                } }
                #[cfg(not(feature="online_sources"))]
                { NavEntrySpec {
                id: "nav-radio",
                icon_path: LISTENFREE_NAV_RADIO,
                label,
                tooltip: Some(
                    tr!(
                        "NAV_UNAVAILABLE_RADIO",
                        "Radio is not yet connected (requires online source #16)"
                    )
                    .into(),
                ),
                message: None,
                active: false,
                enabled,
            } }
            },
            PrimaryNavKey::Songs => NavEntrySpec {
                id: "nav-tracks",
                icon_path: LISTENFREE_NAV_SONGS,
                label: tr!("TRACKS", "Tracks").into(),
                tooltip: None,
                message: Some(ViewSwitchMessage::Tracks),
                active: matches!(sidebar_view, ViewSwitchMessage::Tracks),
                enabled,
            },
            PrimaryNavKey::Albums => NavEntrySpec {
                id: "nav-albums",
                icon_path: LISTENFREE_NAV_ALBUMS,
                label: tr!("ALBUMS", "Albums").into(),
                tooltip: None,
                message: Some(ViewSwitchMessage::Albums),
                active: matches!(
                    sidebar_view,
                    ViewSwitchMessage::Albums | ViewSwitchMessage::Release(_, _)
                ),
                enabled,
            },
            PrimaryNavKey::Artists => NavEntrySpec {
                id: "nav-artists",
                icon_path: LISTENFREE_NAV_ARTISTS,
                label: tr!("ARTISTS", "Artists").into(),
                tooltip: None,
                message: Some(ViewSwitchMessage::Artists),
                active: matches!(
                    sidebar_view,
                    ViewSwitchMessage::Artists | ViewSwitchMessage::Artist(_)
                ),
                enabled,
            },
            PrimaryNavKey::MyFavorites => NavEntrySpec {
                id: "nav-favorites",
                icon_path: LISTENFREE_NAV_FAVORITES,
                label: tr!("NAV_MY_FAVORITES", "My Favorites").into(),
                tooltip: None,
                message: Some(ViewSwitchMessage::MyLists),
                active: sidebar_view == ViewSwitchMessage::MyLists,
                enabled,
            },
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Sidebar);
        let theme = crate::ui::library::album_view::mosaic_host::chrome_theme(cx);
        let sidebar_transparency = cfg!(windows)
            && cx
                .global::<meliora_settings::SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .window_transparency_enabled
            && !crate::ui::library::album_view::mosaic_host::mosaic_active(cx)
            && !crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        let base_dark = {
            let bg = cx.global::<Theme>().background_primary;
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        };
        let sidebar_color = if sidebar_transparency {
            if base_dark {
                gpui::rgba(0x14_1b_24_7a)
            } else {
                gpui::rgba(0xf4_f7_fb_86)
            }
        } else {
            theme.background_primary // projected canvas is transparent over its optical underlay
        };
        let current_view = self.nav_model.read(cx).current();
        let two_column = two_column_enabled(cx);

        let online_detail = {
            #[cfg(feature="online_sources")] {matches!(current_view,ViewSwitchMessage::OnlineCollection(..))}
            #[cfg(not(feature="online_sources"))] {false}
        };
        let sidebar_view = if online_detail || (two_column && current_view.is_detail_page()) {
            self.nav_model
                .read(cx)
                .last_matching(ViewSwitchMessage::is_key_page)
                .unwrap_or(current_view)
        } else {
            current_view
        };

        let sidebar_width = cx.global::<Models>().sidebar_width.clone();
        let sidebar_collapsed_entity = cx.global::<Models>().sidebar_collapsed.clone();
        let animated_sidebar_width = cx.global::<Models>().animated_sidebar_width.clone();
        let collapsed = *sidebar_collapsed_entity.read(cx);
        let target_width =
            compute_sidebar_target_width(collapsed, f32::from(*sidebar_width.read(cx)));

        if self.last_collapsed != collapsed {
            self.last_collapsed = collapsed;
            let from = f32::from(*animated_sidebar_width.read(cx));
            let duration_ms = crate::ui::util::motion_duration_ms(cx,
                compute_tween_duration_ms(from, target_width, reduced_motion_enabled(cx)));
            if duration_ms == 0 {
                self.width_tween = None;
            } else {
                self.width_tween = Some(WidthTween {
                    from,
                    to: target_width,
                    duration_ms,
                    started_at: Instant::now(),
                });
            }
        }

        if let Some(tween) = &self.width_tween {
            let elapsed_ms = tween.started_at.elapsed().as_secs_f32() * 1000.0;
            let (next_width, done) = interpolate_sidebar_width(
                tween.from,
                tween.to,
                elapsed_ms,
                tween.duration_ms as f32,
            );
            if done {
                self.width_tween = None;
                let cur = f32::from(*animated_sidebar_width.read(cx));
                if (cur - target_width).abs() > 0.01 {
                    animated_sidebar_width.update(cx, |v, cx| {
                        *v = px(target_width);
                        cx.notify();
                    });
                }
            } else {
                let cur = f32::from(*animated_sidebar_width.read(cx));
                if (cur - next_width).abs() > 0.01 {
                    animated_sidebar_width.update(cx, |v, cx| {
                        *v = px(next_width);
                        cx.notify();
                    });
                }
                window.request_animation_frame();
            }
        } else {
            let cur = f32::from(*animated_sidebar_width.read(cx));
            if (cur - target_width).abs() > 0.01 {
                animated_sidebar_width.update(cx, |v, cx| {
                    *v = px(target_width);
                    cx.notify();
                });
            }
        }

        let animated_width = *animated_sidebar_width.read(cx);
        let visuals = compute_sidebar_visuals(f32::from(animated_width), collapsed);

        let mut sidebar_content = sidebar()
            .width(animated_width)
            .id("main-sidebar")
            .h_full()
            .max_h_full()
            .bg(sidebar_color)
            .when(sidebar_transparency, |el| {
                el.border_r_1().border_color(if base_dark {
                    gpui::rgba(0xff_ff_ff_1c)
                } else {
                    gpui::rgba(0x1c_26_30_18)
                })
            })
            .pt(px(if cfg!(target_os = "macos") { 8.0 } else { listenfree_navigation::SIDEBAR_BODY_TOP_INSET }))
            .pb(px(0.0))
            .px(px(SIDEBAR_CONTENT_MARGIN))
            .overflow_x_hidden();

        let mut nav_group = div()
            .w_full()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(SIDEBAR_ITEM_GAP));

        // On macOS the system traffic lights occupy the top bar left edge, so
        // keep the brand collapse toggle at the top of the sidebar itself.
        #[cfg(target_os = "macos")]
        {
            let toggle_tip = if collapsed {
                expand_sidebar_label()
            } else {
                collapse_sidebar_label()
            };
            let sidebar_collapsed_for_click = sidebar_collapsed_entity.clone();
            nav_group = nav_group.child(
                div()
                    .id("sidebar-toggle")
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(SIDEBAR_ITEM_HEIGHT))
                    .rounded(px(SIDEBAR_ITEM_RADIUS))
                    .pl(px(listenfree_navigation::SIDEBAR_BRAND_ICON_LEFT))
                    .gap(px(listenfree_navigation::SIDEBAR_BRAND_LABEL_GAP))
                    .overflow_x_hidden()
                    .cursor_pointer()
                    .hover(|el| el.bg(theme.nav_button_hover))
                    .active(|el| el.bg(theme.nav_button_active))
                    .tooltip(build_tooltip(toggle_tip))
                    .on_click(move |_, _, cx| {
                        sidebar_collapsed_for_click.update(cx, |v, cx| {
                            *v = !*v;
                            cx.notify();
                        });
                    })
                    .child(
                        icon(LISTENFREE_SIDEBAR)
                            .size(px(listenfree_navigation::SIDEBAR_BRAND_ICON_SIZE))
                            .flex_shrink_0()
                            .text_color(theme.text),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(19.0))
                            .italic()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .opacity(visuals.label_opacity)
                            .whitespace_nowrap()
                            .child("FreeListen"),
                    ),
            );
        }

        // ListenFree primary navigation order: 发现 / 歌单 / 电台 / 歌曲 / 专辑 / 艺术家 / 我的收藏.
        let settings_open = *cx.global::<Models>().settings_open.read(cx);
        let mosaic = crate::ui::library::album_view::mosaic_host::mosaic_active(cx);
        let artist_bg = crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        #[cfg(feature = "kugou")]
        let float_over_content =
            !mosaic && (settings_open || current_view.draws_under_playback_island());
        for key in PRIMARY_NAV_ORDER {
            let mut spec = Self::build_primary_spec(key, sidebar_view);
            if settings_open {
                spec.active = false;
            }
            nav_group = nav_group.child(Self::nav_entry(
                window,
                cx,
                visuals.show_collapsed_pill,
                visuals.label_opacity,
                &theme,
                spec,
            ));
        }

        // Original AppShell.qml:899-1033: List section hosts the live playback queue
        // (`sidebarQueue`), while user playlists live in 我的收藏 (`MyListsPage`).
        nav_group = nav_group
            .child(div().h(px(SIDEBAR_LIST_SPACER_HEIGHT)).flex_shrink_0())
            .child(section_label(
                tr!("SIDEBAR_LIST_SECTION", "List"),
                visuals.show_collapsed_pill,
                visuals.label_opacity,
                &theme,
            ));

        sidebar_content = sidebar_content
            .gap(px(SIDEBAR_ITEM_GAP))
            .child(nav_group)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(self.queue_list.clone()),
            );

        // Preserve KuGou account entry when built with `--features kugou`.
        #[cfg(feature = "kugou")]
        {
            let profile = shared_client().cached_user_profile();
            let nickname = profile
                .as_ref()
                .filter(|p| !p.nickname.is_empty())
                .map(|p| SharedString::from(p.nickname.clone()));
            let logged_in = nickname.is_some();
            let label: SharedString = nickname.clone().unwrap_or_else(login_label);
            let tooltip_text = nickname.unwrap_or_else(|| tr!("KUGOU_LOGIN").into());

            let kugou_pill = account_pill(
                "kugou-account",
                KUGOU,
                label,
                tooltip_text,
                logged_in,
                visuals.show_collapsed_pill,
                &theme,
                cx.listener(|_, _, _, cx| {
                    crate::ui::settings::open_settings_window_with_section(
                        cx,
                        crate::ui::settings::SettingsSectionKind::Kugou,
                    );
                }),
            );

            let account_row = if visuals.show_collapsed_pill {
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pt(px(4.0))
                    .when(float_over_content, |d| d.pb(px(108.0)))
                    .child(kugou_pill)
            } else {
                div()
                    .w_full()
                    .flex()
                    .pt(px(4.0))
                    .when(float_over_content, |d| d.pb(px(108.0)))
                    .child(kugou_pill)
            };
            sidebar_content = sidebar_content.child(account_row);
        }

        // One uninterrupted frosted surface beneath both brand/header and the
        // navigation + live queue body (`AppShell.qml:835-845`: `sidebarWidth`
        // 216px expanded / 76px collapsed, no hard 1px solid divider line).
        use meliora_ui_core::{canvas_background as canvas, glass::Material};
        let optical = canvas::artwork_panel_glass(cx);
        let dark_shell = {
            let bg = cx.global::<Theme>().background_primary;
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        };
        let tint = if artist_bg {
            gpui::rgba(0x10182038)
        } else if optical {
            Material::Panel.tint_color(canvas::glass_theme(cx).background_secondary)
        } else {
            canvas::sidebar_tint(cx).unwrap_or_else(|| {
                if dark_shell {
                    gpui::rgba(0x141c241f)
                } else {
                    gpui::rgba(0xffffff24)
                }
            })
        };
        let sidebar_content = div().relative().w(animated_width).h_full()
            .when(artist_bg || canvas::active(cx) || !mosaic, |el| el.child(
                div().absolute().top(px(-listenfree_navigation::TOOLBAR_HEIGHT))
                    .left_0().right_0().bottom_0()
                    .when(artist_bg || optical, |d| d.backdrop_filter(Material::Panel.filters()))
                    .bg(tint)
            ))
            .child(sidebar_content);
        div()
            .w(animated_width)
            .h_full()
            .flex_shrink_0()
            .when(!mosaic && !artist_bg && !canvas::active(cx), |el| el.bg(theme.background_primary))
            .child(sidebar_content)
            .into_any_element()
    }
}
