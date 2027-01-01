use crate::design::ICON_MD;
use gpui::{prelude::FluentBuilder, *};

use crate::{
    components::{
        icons::{CHECK, LOCK, icon, icon_shared},
        tooltip::build_tooltip,
    },
    theme::Theme,
};

type ClickEvHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn icon_container() -> Div {
    div()
        .w(px(18.0))
        .h(px(18.0))
        .flex_shrink_0()
        .mr(px(7.0))
        .pt(px(0.5))
        .my_auto()
        .flex()
        .items_center()
        .justify_center()
}

/// Shared left gutter, icon size and foreground treatment for right-click menus
/// with their own keyboard/animation controllers.
pub fn menu_icon_slot(path: &'static str, color: Rgba) -> Div {
    icon_container().child(icon(path).size(ICON_MD).text_color(color))
}

pub fn song_action_icon(command: &str) -> &'static str {
    use crate::components::icons::*;
    match command {
        "play_now" => PLAY,
        "play_next" => NEXT_TRACK,
        "favorite" => HEART,
        "add_to_queue" => PLUS,
        "add_to_playlist" => PLAYLIST_ADD,
        "download" => DOWNLOAD,
        "edit_tags" => PENCIL,
        "show_in_explorer" => FOLDER_SEARCH,
        "remove_from_library" => MINUS,
        "remove_from_playlist" | "remove_queue" => PLAYLIST_REMOVE,
        "delete_from_disk" => TRASH,
        _ => MENU,
    }
}

/// Neutral, opaque hover feedback is independent of artwork-derived accents.
#[derive(Clone, Copy)]
pub struct MenuHighlight {
    pub hover: Rgba,
    pub pressed: Rgba,
    pub hover_border: Rgba,
    pub pressed_border: Rgba,
}

pub fn menu_highlight(theme: &Theme) -> MenuHighlight {
    // The normal foreground is light in the night theme and dark in the day
    // theme, including when the primary background samples album artwork.
    let text = theme.text;
    let dark = 0.2126 * text.red + 0.7152 * text.green + 0.0722 * text.blue > 0.5;
    if dark {
        MenuHighlight {
            hover: rgb(0x3d3d3d),
            pressed: rgb(0x4c4c4c),
            hover_border: rgb(0x484848),
            pressed_border: rgb(0x585858),
        }
    } else {
        MenuHighlight {
            hover: rgb(0xe0e0e0),
            pressed: rgb(0xcfcfcf),
            hover_border: rgb(0xd6d6d6),
            pressed_border: rgb(0xc5c5c5),
        }
    }
}

/// Apply the song table's row chrome without installing a click handler.
/// Custom menu state machines retain their own keyboard and pointer dispatch.
pub fn menu_row_chrome(row: Stateful<Div>, theme: &Theme) -> Stateful<Div> {
    row.rounded(px(theme.radius_sm))
        .flex()
        .items_center()
        .px(px(6.0))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .border_1()
        .bg(theme.menu_item)
}

/// Same single GPU glass surface as the standard song table context popup.
pub fn context_menu_surface(surface: Div, theme: &Theme) -> Div {
    surface
        .border_1()
        .shadow_lg()
        .rounded(px(theme.radius_md))
        .border_color(theme.elevated_border_color)
        .bg(crate::glass::Material::Popover.tint_color(theme.elevated_background))
        .backdrop_filter(crate::glass::Material::Popover.filters())
        .text_color(theme.text)
}

/// 所有菜单项变体共用的基础。
///
/// 有意不做成组件：绝不要直接渲染它——一律通过具体菜单项类型，例如 [`MenuItem`] 或
/// [`CheckMenuItem`]。
struct BaseMenuItem {
    id: ElementId,
    name: SharedString,
    on_click: ClickEvHandler,
    disabled: bool,
    non_interactive: bool,
    tooltip: Option<SharedString>,
    text_color: Option<Rgba>,
}

impl BaseMenuItem {
    pub fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        func: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: text.into(),
            on_click: Box::new(func),
            disabled: false,
            non_interactive: false,
            tooltip: None,
            text_color: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn text_color(mut self, color: Rgba) -> Self {
        self.text_color = Some(color);
        self
    }

    pub fn render(
        self,
        theme: &Theme,
        icon_slot: impl IntoElement,
        right_element: Option<AnyElement>,
    ) -> impl IntoElement {
        let text_color = if self.disabled {
            Some(theme.text_disabled)
        } else {
            self.text_color
        };
        let base = menu_row_chrome(div().id(self.id), theme)
            .pt(px(5.0))
            .pb(px(5.0))
            .line_height(rems(1.25))
            .min_w_full()
            .child(icon_slot)
            .child(
                div()
                    .ml(px(2.0))
                    .child(self.name)
                    .flex_1()
                    .when_some(text_color, |this, color| this.text_color(color)),
            )
            .when_some(right_element, |this, el| {
                this.child(div().ml(px(12.0)).child(el))
            })
            .when_some(self.tooltip, |this, text| {
                // 由过渡闸控的重绘（scrollbar.rs 的模式）：进入时不需要一次——tooltip 机制在
                // tooltip 真正显示时会刷新窗口，而内建 hover 样式自己在翻转时重绘。离开时仍要
                // 刷新，因为指针可能在没有任何另一次 MouseMove 的情况下离开窗口，而正是这次重绘
                // 让 tooltip 的 prepaint 检查能把它隐藏掉。
                this.tooltip(build_tooltip(text))
                    .on_hover(|hovered, window, _| {
                        if !*hovered {
                            window.refresh();
                        }
                    })
            });

        if self.disabled || self.non_interactive {
            base.cursor_default()
        } else {
            let highlight = menu_highlight(theme);
            base.on_click(self.on_click)
                .hover(|this| this.bg(highlight.hover).border_color(highlight.hover_border))
                .active(|this| this.bg(highlight.pressed).border_color(highlight.pressed_border))
        }
    }
}

#[derive(IntoElement)]
pub struct MenuItem {
    base: BaseMenuItem,
    icon_path: Option<SharedString>,
    icon_color: Option<Rgba>,
    never_icon: bool,
}

impl MenuItem {
    pub fn new(
        id: impl Into<ElementId>,
        icon: Option<impl Into<SharedString>>,
        text: impl Into<SharedString>,
        func: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            base: BaseMenuItem::new(id, text, func),
            icon_path: icon.map(|v| v.into()),
            icon_color: None,
            never_icon: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.base = self.base.disabled(disabled);
        self
    }

    pub fn text_color(mut self, color: Rgba) -> Self {
        self.base = self.base.text_color(color);
        self
    }

    pub fn icon_color(mut self, color: Rgba) -> Self {
        self.icon_color = Some(color);
        self
    }

    pub fn never_icon(mut self) -> Self {
        self.never_icon = true;
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.global::<Theme>();

        if self.never_icon {
            self.base.render(theme, div(), None)
        } else {
            let icon_color = if self.base.disabled {
                theme.text_disabled
            } else {
                self.icon_color.unwrap_or(theme.text_secondary)
            };
            let icon = icon_container().when_some(self.icon_path, |this, icon_path| {
                this.child(icon_shared(icon_path).size(ICON_MD).text_color(icon_color))
            });

            self.base.render(theme, icon, None)
        }
    }
}

#[derive(IntoElement)]
pub struct CheckMenuItem {
    base: BaseMenuItem,
    checked: bool,
}

impl CheckMenuItem {
    pub fn new(
        id: impl Into<ElementId>,
        checked: bool,
        text: impl Into<SharedString>,
        func: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            base: BaseMenuItem::new(id, text, func),
            checked,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.base = self.base.disabled(disabled);
        self
    }
}

impl RenderOnce for CheckMenuItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.global::<Theme>();

        let icon_path = if self.base.disabled {
            Some(LOCK)
        } else if self.checked {
            Some(CHECK)
        } else {
            None
        };

        let icon = icon_container().when_some(icon_path, |this, path| {
            this.child(icon(path).size(ICON_MD).text_color(if self.base.disabled {
                theme.text_disabled
            } else {
                theme.text_secondary
            }))
        });

        self.base.render(theme, icon, None)
    }
}

/// 用于在视觉上分组菜单项的一条水平分隔线。
#[derive(IntoElement)]
pub struct MenuSeparator;

impl RenderOnce for MenuSeparator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.global::<Theme>();

        div()
            .min_w_full()
            .h(px(1.0))
            .flex_shrink_0()
            .bg(theme.elevated_border_color)
            .mx(px(4.0))
            .my(px(2.0))
    }
}

/// 创建一个标准菜单项，图标可选。
pub fn menu_item(
    id: impl Into<ElementId>,
    icon: Option<impl Into<SharedString>>,
    text: impl Into<SharedString>,
    func: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    MenuItem::new(id, icon, text, func)
}

/// 创建一个可勾选菜单项。
pub fn menu_check_item(
    id: impl Into<ElementId>,
    checked: bool,
    text: impl Into<SharedString>,
    func: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> CheckMenuItem {
    CheckMenuItem::new(id, checked, text, func)
}

/// 创建一个菜单分隔项。
pub fn menu_separator() -> MenuSeparator {
    MenuSeparator
}

/// 菜单项的容器。
#[derive(IntoElement)]
pub struct Menu {
    items: Vec<AnyElement>,
    div: Div,
}

impl Menu {
    /// 往菜单里追加一项。
    pub fn item(mut self, item: impl IntoElement) -> Self {
        self.items.push(item.into_any_element());
        self
    }
}

impl Styled for Menu {
    fn style(&mut self) -> &mut StyleRefinement {
        self.div.style()
    }
}

impl RenderOnce for Menu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.div
            .min_w(px(200.0))
            .px(px(4.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .children(self.items)
    }
}

/// 创建一个空的菜单容器。
pub fn menu() -> Menu {
    Menu {
        items: vec![],
        div: div(),
    }
}

#[cfg(test)]
mod context_icon_tests {
    use super::{menu_highlight, song_action_icon};
    use crate::theme::Theme;
    use gpui::rgb;
    use crate::components::icons::*;

    #[test]
    fn menu_highlight_is_opaque_neutral_and_theme_aware() {
        let day = menu_highlight(&Theme::light());
        let night = menu_highlight(&Theme::default());
        assert_eq!(day.hover, rgb(0xe0e0e0));
        assert_eq!(day.pressed, rgb(0xcfcfcf));
        assert_eq!(night.hover, rgb(0x3d3d3d));
        assert_eq!(night.pressed, rgb(0x4c4c4c));
        for color in [day.hover, day.pressed, night.hover, night.pressed] {
            assert_eq!(color.alpha, 1.);
            assert_eq!(color.red, color.green);
            assert_eq!(color.green, color.blue);
        }
    }

    #[test]
    fn shared_song_actions_have_semantic_icons() {
        for (command, path) in [
            ("play_now", PLAY), ("play_next", NEXT_TRACK), ("favorite", HEART),
            ("add_to_queue", PLUS), ("add_to_playlist", PLAYLIST_ADD),
            ("download", DOWNLOAD), ("edit_tags", PENCIL),
            ("show_in_explorer", FOLDER_SEARCH), ("remove_from_library", MINUS),
            ("remove_from_playlist", PLAYLIST_REMOVE), ("remove_queue", PLAYLIST_REMOVE),
            ("delete_from_disk", TRASH),
        ] {
            assert_eq!(song_action_icon(command), path);
            assert_ne!(path, MENU);
        }
    }
}
