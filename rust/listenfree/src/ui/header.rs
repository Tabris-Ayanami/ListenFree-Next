#[cfg(target_os = "macos")]
use super::library::sidebar::listenfree_navigation::MACOS_TRAFFIC_LIGHT_SPACER;
#[cfg(not(target_os = "macos"))]
use super::library::sidebar::listenfree_navigation::{
    TRAFFIC_BUTTON_GAP, TRAFFIC_DOT_SIZE, TRAFFIC_HIT_WIDTH,
};
use super::{
    library::{
        NavigationHistory, ViewSwitchMessage,
        sidebar::{
            collapse_sidebar_label, expand_sidebar_label,
            listenfree_navigation::{
                HEADER_PADDING_X, HEADER_RIGHT_GAP, SIDEBAR_BRAND_ICON_SIZE,
                SIDEBAR_BRAND_LABEL_GAP, SIDEBAR_CONTENT_MARGIN, SIDEBAR_ICON_LEFT,
                SIDEBAR_LABEL_RIGHT, TOOLBAR_CONTROL_HEIGHT, TOOLBAR_HEIGHT,
                compute_header_search_metrics, compute_sidebar_visuals,
            },
        },
    },
    models::Models,
    theme::{LIGHT_THEME_ID, Theme},
};
#[cfg(not(target_os = "macos"))]
use crate::ui::components::icons::{CROSS, LISTENFREE_SIDEBAR, MAXIMIZE, MINIMIZE, MINUS};
use crate::ui::design::{ICON_MD, ICON_SM};
use crate::ui::{
    components::input::TextInput,
    components::{
        icons::{
            ARROW_LEFT, ARROW_RIGHT, FOLDER_BOLT, FOLDER_SEARCH, MOON, SEARCH, SETTINGS, SUN, icon,
        },
        tooltip::{build_complex_tooltip, build_tooltip},
    },
    global_actions::Search,
};
use cntp_i18n::tr;
use gpui::{prelude::FluentBuilder, *};
use meliora_library::scan::ScanEvent;
use meliora_settings::{Settings, SettingsGlobal, save_settings};

/// Stop left-press from bubbling to the draggable titlebar while preserving
/// the control's own `on_click` handler.
fn swallow_titlebar_drag(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// ListenFree `RoundIconButton` / `TopGlyph` circular 32×32 top-bar icon button.
fn header_round_button(
    id: &'static str,
    icon_path: &'static str,
    tooltip: SharedString,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(TOOLBAR_CONTROL_HEIGHT))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .occlude()
        .tooltip(build_tooltip(tooltip))
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|el| el.bg(theme.nav_button_hover))
                .active(|el| el.bg(theme.nav_button_active))
        })
        .when(!enabled, |this| this.opacity(0.35).cursor_default())
        .child(icon(icon_path).size(ICON_MD).text_color(theme.text))
}

// ─── 导航按钮（后退/前进） ───────────────────────────────────────────────

/// 一个前进/后退箭头，接线为把它的消息发进导航历史。
fn nav_switch_button(
    id: &'static str,
    icon_path: &'static str,
    message: ViewSwitchMessage,
    tooltip: SharedString,
    can_go: bool,
    vsm: &Entity<NavigationHistory>,
    theme: &Theme,
) -> impl IntoElement {
    let btn = header_round_button(id, icon_path, tooltip, can_go, theme);
    if can_go {
        let vsm = vsm.clone();
        btn.on_click(move |_, _, cx| {
            vsm.update(cx, |_, cx| cx.emit(message));
        })
        .into_any_element()
    } else {
        btn.into_any_element()
    }
}

#[derive(IntoElement)]
pub struct NavButtons {}

impl RenderOnce for NavButtons {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let vsm = cx.global::<Models>().switcher_model.clone();
        let can_go_back = vsm.read(cx).can_go_back();
        let can_go_forward = vsm.read(cx).can_go_forward();

        div()
            .flex()
            .items_center()
            .occlude()
            .flex_shrink_0()
            .gap(px(2.0))
            .child(nav_switch_button(
                "back",
                ARROW_LEFT,
                ViewSwitchMessage::Back,
                tr!("ACTION_GO_BACK").into(),
                can_go_back,
                &vsm,
                theme,
            ))
            .child(nav_switch_button(
                "forward",
                ARROW_RIGHT,
                ViewSwitchMessage::Forward,
                tr!("ACTION_GO_FORWARD").into(),
                can_go_forward,
                &vsm,
                theme,
            ))
    }
}

pub fn nav_buttons() -> impl IntoElement {
    NavButtons {}
}

#[cfg(not(target_os = "macos"))]
#[derive(Clone, Copy)]
enum TrafficAction {
    Minimize,
    Maximize,
    Close,
}

#[cfg(not(target_os = "macos"))]
fn traffic_button(action: TrafficAction, reveal_glyph: bool, window: &Window) -> impl IntoElement {
    let is_maximized = window.is_maximized();
    let (id, control_area, glyph, fill, border, tooltip_text) = match action {
        TrafficAction::Minimize => (
            "win-minimize",
            WindowControlArea::Min,
            MINUS,
            rgb(0x2fc866),
            rgb(0x259c50),
            SharedString::from(tr!("WINDOW_MINIMIZE", "Minimize")),
        ),
        TrafficAction::Maximize => {
            let glyph = if is_maximized { MINIMIZE } else { MAXIMIZE };
            let tip = if is_maximized {
                tr!("WINDOW_RESTORE", "Restore")
            } else {
                tr!("WINDOW_MAXIMIZE", "Maximize")
            };
            (
                "win-maximize",
                WindowControlArea::Max,
                glyph,
                rgb(0xffbf18),
                rgb(0xc79513),
                SharedString::from(tip),
            )
        }
        TrafficAction::Close => (
            "win-close",
            WindowControlArea::Close,
            CROSS,
            rgb(0xff5f57),
            rgb(0xc74a44),
            SharedString::from(tr!("CLOSE")),
        ),
    };

    div()
        .id(id)
        .w(px(TRAFFIC_HIT_WIDTH))
        .h(px(TOOLBAR_CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .occlude()
        .window_control_area(control_area)
        .tooltip(build_tooltip(tooltip_text))
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .on_click(move |_, window, cx| match action {
            TrafficAction::Minimize => {
                if !cfg!(target_os = "windows") {
                    window.minimize_window();
                }
            }
            TrafficAction::Maximize => {
                if !cfg!(target_os = "windows") {
                    window.zoom_window();
                }
            }
            TrafficAction::Close => {
                meliora_ui_core::request_tray_close(window, cx);
            }
        })
        .child(
            div()
                .size(px(TRAFFIC_DOT_SIZE))
                .rounded_full()
                .bg(fill)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_center()
                .when(reveal_glyph, |dot| {
                    dot.child(icon(glyph).size(px(9.0)).text_color(rgba(0x000000b8)))
                }),
        )
}

#[cfg(not(target_os = "macos"))]
fn traffic_cluster(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let traffic_hover = window.use_keyed_state("top-traffic-hover", cx, |_, _| false);
    let reveal_glyph = *traffic_hover.read(cx);

    div()
        .id("top-traffic-cluster")
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(TRAFFIC_BUTTON_GAP))
        .occlude()
        .on_hover(move |hover, _, cx| {
            if *traffic_hover.read(cx) != *hover {
                traffic_hover.write(cx, *hover);
            }
        })
        // ListenFree WindowTrafficButton order: Minimize → Maximize → Close.
        .child(traffic_button(
            TrafficAction::Minimize,
            reveal_glyph,
            window,
        ))
        .child(traffic_button(
            TrafficAction::Maximize,
            reveal_glyph,
            window,
        ))
        .child(traffic_button(TrafficAction::Close, reveal_glyph, window))
}

pub struct Header {
    scan_status: Entity<ScanStatus>,
    settings: Entity<Settings>,
    local_filter: Entity<TextInput>,
}

impl Header {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let animated_sidebar_width = cx.global::<Models>().animated_sidebar_width.clone();
            cx.observe(&animated_sidebar_width, |_, _, cx| cx.notify())
                .detach();

            let sidebar_collapsed = cx.global::<Models>().sidebar_collapsed.clone();
            cx.observe(&sidebar_collapsed, |_, _, cx| cx.notify())
                .detach();

            // Observe navigation history so Back/Forward disabled states stay fresh.
            let nav_model = cx.global::<Models>().switcher_model.clone();
            let filter_focus = cx.focus_handle();
            let local_filter = TextInput::new(
                cx,
                filter_focus,
                None,
                Some(tr!("MY_LISTS_FILTER_PLACEHOLDER", "Filter favorites").into()),
                None,
            );
            let nav_for_filter = nav_model.clone();
            cx.subscribe(
                &local_filter,
                move |_: &mut Header, _, text: &SharedString, cx| {
                    nav_for_filter.update(cx, |nav, cx| {
                        if nav.current() == ViewSwitchMessage::MyLists
                            && nav.set_route_filter(ViewSwitchMessage::MyLists, text.as_ref())
                        {
                            cx.notify();
                        }
                    });
                },
            )
            .detach();
            cx.observe(&nav_model, |this: &mut Header, nav, cx| {
                if nav.read(cx).current() == ViewSwitchMessage::MyLists {
                    let value = nav.read(cx).route_filter(ViewSwitchMessage::MyLists);
                    if this.local_filter.read(cx).content.as_ref().trim() != value {
                        let value: SharedString = value.to_owned().into();
                        this.local_filter
                            .update(cx, |input, cx| input.set_value(cx, value));
                    }
                }
                cx.notify();
            })
            .detach();

            // Observe settings so the top-right Theme button flips MOON/SUN immediately.
            let settings = cx.global::<SettingsGlobal>().model.clone();
            cx.observe(&settings, |_, _, cx| cx.notify()).detach();

            Self {
                scan_status: ScanStatus::new(cx),
                settings,
                local_filter,
            }
        })
    }
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Header);
        let theme = cx.global::<Theme>().clone();
        let decorations = window.window_decorations();
        let bg = theme.background_primary;
        let is_light = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue >= 0.5;
        let collapsed = *cx.global::<Models>().sidebar_collapsed.read(cx);
        let sidebar_width = *cx.global::<Models>().animated_sidebar_width.read(cx);
        let viewport_width = f32::from(window.viewport_size().width);

        #[cfg(not(target_os = "macos"))]
        let search_metrics =
            compute_header_search_metrics(viewport_width, f32::from(sidebar_width), true);
        #[cfg(target_os = "macos")]
        let search_metrics =
            compute_header_search_metrics(viewport_width, MACOS_TRAFFIC_LIGHT_SPACER, false);

        let settings_button = header_round_button(
            "open-settings",
            SETTINGS,
            tr!("SETTINGS").into(),
            true,
            &theme,
        )
        .on_click(|_, _, cx| {
            crate::ui::settings::open_settings_window(cx);
        });

        let theme_button = {
            let settings = self.settings.clone();
            header_round_button(
                "toggle-theme",
                if is_light { MOON } else { SUN },
                tr!("INTERFACE_THEME").into(),
                true,
                &theme,
            )
            .on_click(move |_, _, cx| {
                settings.update(cx, |s, cx| {
                    s.interface.theme =
                        Some(if is_light { "dark" } else { LIGHT_THEME_ID }.to_string());
                    save_settings(cx, s);
                    cx.notify();
                });
            })
        };

        let mut bar = div()
            .id("titlebar")
            .w_full()
            .min_h(px(TOOLBAR_HEIGHT))
            .max_h(px(TOOLBAR_HEIGHT))
            .bg(theme.background_primary)
            .flex()
            .items_center()
            .flex_shrink_0()
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(not(target_os = "windows")), |this| {
                this.on_mouse_down(MouseButton::Left, move |ev, window, _| {
                    if ev.click_count != 2 {
                        window.start_window_move();
                    }
                })
                .on_click(|ev, window, _| {
                    if ev.click_count() == 2 {
                        window.zoom_window();
                    }
                })
            })
            .map(|el| match decorations {
                Decorations::Server => el,
                Decorations::Client { tiling } => el
                    .when(!(tiling.top || tiling.left), |d| {
                        d.rounded_tl(px(theme.radius_md))
                    })
                    .when(!(tiling.top || tiling.right), |d| {
                        d.rounded_tr(px(theme.radius_md))
                    }),
            });

        // Windows / Linux: sidebar-matched top-left brand collapse toggle.
        #[cfg(not(target_os = "macos"))]
        {
            let visuals = compute_sidebar_visuals(f32::from(sidebar_width), collapsed);
            let sidebar_collapsed_entity = cx.global::<Models>().sidebar_collapsed.clone();
            let toggle_tip = if collapsed {
                expand_sidebar_label()
            } else {
                collapse_sidebar_label()
            };

            bar = bar.child(
                div()
                    .w(sidebar_width)
                    .h_full()
                    .px(px(SIDEBAR_CONTENT_MARGIN))
                    .flex_shrink_0()
                    .bg(theme.background_primary)
                    .border_r_1()
                    .border_color(theme.border_color)
                    .flex()
                    .items_center()
                    .when(visuals.show_collapsed_pill, |this| this.justify_center())
                    .child(
                        div()
                            .id("header-sidebar-toggle")
                            .h(px(TOOLBAR_CONTROL_HEIGHT))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .occlude()
                            .overflow_x_hidden()
                            .when(visuals.show_collapsed_pill, |this| {
                                this.w(px(42.0)).justify_center()
                            })
                            .when(!visuals.show_collapsed_pill, |this| {
                                this.w_full()
                                    .pl(px(SIDEBAR_ICON_LEFT))
                                    .pr(px(SIDEBAR_LABEL_RIGHT))
                                    .gap(px(SIDEBAR_BRAND_LABEL_GAP))
                            })
                            .hover(|el| el.bg(theme.nav_button_hover))
                            .active(|el| el.bg(theme.nav_button_active))
                            .tooltip(build_tooltip(toggle_tip))
                            .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                            .on_click(move |_, _, cx| {
                                sidebar_collapsed_entity.update(cx, |v, cx| {
                                    *v = !*v;
                                    cx.notify();
                                });
                            })
                            .child(
                                icon(LISTENFREE_SIDEBAR)
                                    .size(px(SIDEBAR_BRAND_ICON_SIZE))
                                    .flex_shrink_0()
                                    .text_color(theme.text),
                            )
                            .when(!visuals.show_collapsed_pill, |this| {
                                this.child(
                                    div()
                                        .text_color(theme.text)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(16.0))
                                        .opacity(visuals.label_opacity)
                                        .whitespace_nowrap()
                                        .child("ListenFree"),
                                )
                            }),
                    ),
            );
        }

        // macOS reserves the top-left corner for native traffic lights.
        #[cfg(target_os = "macos")]
        {
            bar = bar.child(div().w(px(MACOS_TRAFFIC_LIGHT_SPACER)).flex_shrink_0());
        }

        let mut right_cluster = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(HEADER_RIGHT_GAP))
            .child(self.scan_status.clone())
            .child(theme_button)
            .child(settings_button);

        #[cfg(not(target_os = "macos"))]
        {
            right_cluster = right_cluster.child(traffic_cluster(window, cx));
        }

        let top_content = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .px(px(HEADER_PADDING_X))
            .flex()
            .items_center()
            .gap(px(HEADER_RIGHT_GAP))
            .child(nav_buttons())
            .child(
                if cx.global::<Models>().switcher_model.read(cx).current()
                    == ViewSwitchMessage::MyLists
                {
                    div()
                        .id("my-lists-route-filter")
                        .occlude()
                        .flex()
                        .items_center()
                        .w(px(search_metrics.search_width))
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .h(px(TOOLBAR_CONTROL_HEIGHT))
                        .px(px(8.0))
                        .gap(px(6.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(theme.border_color)
                        .bg(theme.background_secondary)
                        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                        .child(
                            div()
                                .id("my-lists-global-search")
                                .cursor_pointer()
                                .flex_shrink_0()
                                .tooltip(build_tooltip(tr!("SEARCH_PLACEHOLDER")))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(Search), cx)
                                })
                                .child(icon(SEARCH).size(ICON_SM).text_color(theme.text_secondary)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_xs()
                                .text_color(theme.text)
                                .child(self.local_filter.clone()),
                        )
                        .into_any_element()
                } else {
                    search_bar_sized(
                        cx,
                        search_metrics.search_width,
                        search_metrics.show_shortcut_hint,
                    )
                    .into_any_element()
                },
            )
            .child(div().flex_1().min_w(px(8.0)))
            .child(right_cluster);

        bar.child(top_content)
    }
}

pub struct ScanStatus {
    scan_model: Entity<ScanEvent>,
}

impl ScanStatus {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let scan_model = cx.global::<Models>().scan_state.clone();

        cx.new(|cx| {
            cx.observe(&scan_model, |_, _, cx| {
                cx.notify();
            })
            .detach();

            Self { scan_model }
        })
    }
}

impl Render for ScanStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let status = self.scan_model.read(cx);
        let scan_icon = match status {
            ScanEvent::Cleaning
            | ScanEvent::PlaylistsUpdated(_)
            | ScanEvent::ScanProgress { .. }
            | ScanEvent::WaitingForMissingFolderDecision { .. } => Some(FOLDER_SEARCH),
            ScanEvent::ScanCompleteWatching { .. } => Some(FOLDER_BOLT),
            ScanEvent::ScanCompleteIdle { .. } | ScanEvent::TargetedRescanComplete { .. } => None,
        };

        div()
            .id("scan-status")
            .flex()
            .items_center()
            .text_sm()
            .when_some(scan_icon, |this, scan_icon| {
                this.child(
                    div()
                        .mr(px(4.0))
                        .flex()
                        .items_center()
                        .child(icon(scan_icon).size(ICON_SM)),
                )
            })
            .tooltip(build_complex_tooltip(|_, cx| {
                let theme = cx.global::<Theme>();
                div()
                    .max_w(px(350.))
                    .text_color(theme.text)
                    .child(
                        div()
                            .mb(px(2.0))
                            .font_weight(FontWeight::BOLD)
                            .child(tr!("SCAN_WATCHING_TOOLTIP_HEADER", "Watching for changes")),
                    )
                    .child(div().child(tr!(
                        "SCAN_WATCHING_TOOLTIP_BODY",
                        "ListenFree is watching your files for updates and will automatically \
                        update the library when changes are made."
                    )))
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .child(tr!(
                                "SCAN_WATCHING_TOOLTIP_DISABLE_HINT",
                                "You can disable this functionality in the library settings."
                            )),
                    )
            }))
            .text_color(theme.text_secondary)
            .child(match status {
                ScanEvent::ScanCompleteIdle { .. }
                | ScanEvent::ScanCompleteWatching { .. }
                | ScanEvent::TargetedRescanComplete { .. }
                | ScanEvent::Cleaning
                | ScanEvent::PlaylistsUpdated(_) => SharedString::from(""),
                ScanEvent::ScanProgress { current, total } => {
                    if *total == u64::MAX {
                        let quantized = current / 100 * 100;
                        tr!(
                            "SCAN_PROGRESS_DISCOVERING",
                            "Scanning {{current}} files...",
                            current = quantized
                        )
                        .into()
                    } else {
                        tr!(
                            "SCAN_PROGRESS_SCANNING",
                            "Scanning {{percentage}}%",
                            percentage = (*current as f64 / *total as f64 * 100.0).round()
                        )
                        .into()
                    }
                }
                ScanEvent::WaitingForMissingFolderDecision { .. } => {
                    tr!("SCANNING_MISSING_DIALOG_TITLE").into()
                }
            })
    }
}

fn search_bar_sized(cx: &App, width: f32, show_shortcut_hint: bool) -> impl IntoElement {
    let theme = cx.global::<Theme>();
    let hint=show_shortcut_hint.then(||super::settings::shortcut_host::search_hint(cx)).flatten();

    div()
        .id("search-bar")
        .occlude()
        .flex()
        .items_center()
        .justify_between()
        .flex_shrink(1.0)
        .w(px(width))
        .min_w(px(0.0))
        .h(px(TOOLBAR_CONTROL_HEIGHT))
        .px(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme.border_color)
        .bg(theme.background_secondary)
        .cursor(CursorStyle::PointingHand)
        .hover(|style: StyleRefinement| {
            style
                .bg(theme.elevated_background)
                .border_color(theme.button_primary_border)
        })
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(Search), cx);
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap(px(8.0))
                .child(
                    icon(SEARCH)
                        .size(ICON_SM)
                        .flex_shrink_0()
                        .text_color(theme.text_secondary),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .child(tr!("SEARCH_PLACEHOLDER", "Search songs, artists or lyrics")),
                ),
        )
        .when_some(hint, |this,hint| {
            this.child(
                div()
                    .flex_shrink_0()
                    .ml(px(6.0))
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded_sm()
                    .border_1()
                    .border_color(theme.border_color)
                    .bg(theme.background_primary)
                    .text_color(theme.text_secondary)
                    .text_size(px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(hint),
            )
        })
}

/// 顶栏搜索框：保留现有公开签名，点击后打开搜索调色板。
pub fn search_bar(cx: &App) -> impl IntoElement {
    search_bar_sized(cx, 260.0, true)
}
