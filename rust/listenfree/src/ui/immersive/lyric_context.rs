//! Original LyricsPanel.qml:307, 693–920.  Settings share the same actual
//! InterfaceSettings entity as SettingsPage; no second preferences store.
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Rgba, SharedString, StatefulInteractiveElement, Styled, div, px, rgba,
};
use meliora_settings::{SettingsGlobal, interface::InterfaceSettings, save_settings};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Change {
    Alignment(&'static str),
    Anchor(&'static str),
    ResetSize,
    Smaller,
    Larger,
}
pub(super) fn apply(settings: &mut InterfaceSettings, change: Change) -> bool {
    match change {
        Change::Alignment(value @ ("Left" | "Center" | "Right")) => {
            if settings.lyrics_alignment == value {
                return false;
            }
            settings.lyrics_alignment = value.into();
        }
        Change::Anchor(value @ ("Upper" | "Center" | "Lower")) => {
            if settings.lyrics_current_line_anchor == value {
                return false;
            }
            settings.lyrics_current_line_anchor = value.into();
        }
        Change::ResetSize | Change::Smaller | Change::Larger => {
            let old = settings.lyrics_text_size.clamp(16, 48);
            let new = match change {
                Change::ResetSize => 28,
                Change::Smaller => old.saturating_sub(2).max(16),
                Change::Larger => (old + 2).min(48),
                _ => unreachable!(),
            };
            if new == settings.lyrics_text_size {
                return false;
            }
            settings.lyrics_text_size = new;
        }
        _ => return false,
    }
    true
}

fn save(cx: &mut App, change: Change) {
    let model = cx.global::<SettingsGlobal>().model.clone();
    model.update(cx, |s, cx| {
        if apply(&mut s.interface, change) {
            save_settings(cx, s);
            cx.notify();
        }
    });
}

// QML Popup: panel width/height minus 16, cursor anchored with 8px edge
// margins, including when the user shrinks a window with the menu open.
pub(super) fn placement(panel_w: f32, panel_h: f32, x: f32, y: f32) -> (f32, f32, f32, f32) {
    let width = (panel_w - 16.).clamp(0., 330.);
    let height = (panel_h - 16.).clamp(0., 252.);
    let x = x.clamp(8., (panel_w - width - 8.).max(8.));
    let y = y.clamp(8., (panel_h - height - 8.).max(8.));
    (x, y, width, height)
}
#[derive(Clone, Copy)]
struct Palette {
    text: Rgba,
    secondary: Rgba,
    border: Rgba,
    control: Rgba,
    hover: Rgba,
    action: Rgba,
    action_hover: Rgba,
    action_pressed: Rgba,
    action_border: Rgba,
    segment: Rgba,
    segment_hover: Rgba,
    segment_selected: Rgba,
}
impl Palette {
    fn from_app(cx: &App) -> Self {
        let t = meliora_ui_core::canvas_background::glass_theme(cx);
        let dark = t.background_primary.red * 0.2126
            + t.background_primary.green * 0.7152
            + t.background_primary.blue * 0.0722
            < 0.5;
        Self {
            text: rgba(if dark { 0xf3f6f8ff } else { 0x20262bff }),
            secondary: rgba(if dark { 0xbdc6cdff } else { 0x68747cff }),
            border: rgba(if dark { 0xffffff56 } else { 0xffffff8f }),
            control: rgba(if dark { 0x37424cb9 } else { 0xf6f6f6c8 }),
            hover: rgba(if dark { 0x495661e0 } else { 0xffffffef }),
            action: rgba(if dark { 0xffffff24 } else { 0x606a7418 }),
            action_hover: rgba(if dark { 0xffffff38 } else { 0x606a7429 }),
            action_pressed: rgba(if dark { 0xffffff50 } else { 0x606a7440 }),
            action_border: rgba(if dark { 0xffffff24 } else { 0x606a7416 }),
            segment: rgba(if dark { 0x30394226 } else { 0xf1f2f38a }),
            segment_hover: rgba(if dark { 0x35414bff } else { 0xeaebedff }),
            segment_selected: rgba(if dark { 0x53606aff } else { 0xdfe1e3ff }),
        }
    }
}
pub(super) fn surface(cx: &App) -> (Rgba, Rgba) {
    let t = meliora_ui_core::canvas_background::glass_theme(cx);
    let dark = t.background_primary.red * 0.2126
        + t.background_primary.green * 0.7152
        + t.background_primary.blue * 0.0722
        < 0.5;
    (
        rgba(if dark { 0x2d3740f0 } else { 0xfffffff2 }),
        rgba(if dark { 0xffffff56 } else { 0xffffff8f }),
    )
}
fn section(
    title: &'static str,
    options: [(&'static str, &'static str); 3],
    selected: &str,
    anchor: bool,
    palette: Palette,
    interactive: bool,
) -> Div {
    let mut row = div()
        .w_full()
        .h(px(34.))
        .rounded(px(10.))
        .border_1()
        .border_color(palette.border)
        .bg(palette.segment)
        .p(px(2.))
        .gap(px(2.))
        .flex();
    for (index, (label, value)) in options.into_iter().enumerate() {
        let active = selected.eq_ignore_ascii_case(value);
        let change = if anchor {
            Change::Anchor(value)
        } else {
            Change::Alignment(value)
        };
        row = row.child(
            div()
                .id((
                    if anchor {
                        "lyric-menu-anchor"
                    } else {
                        "lyric-menu-alignment"
                    },
                    index,
                ))
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(palette.text)
                .when(active, |d| d.bg(palette.segment_selected))
                .when(interactive && !active, |d| {
                    d.hover(|d| d.bg(palette.segment_hover))
                })
                .when(interactive, |d| {
                    d.cursor_pointer().on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        save(cx, change);
                    })
                })
                .child(label),
        );
    }
    div()
        .w_full()
        .h(px(58.))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.secondary)
                .child(title),
        )
        .child(row)
}
fn font_button(
    label: &'static str,
    change: Change,
    enabled: bool,
    p: Palette,
    interactive: bool,
) -> AnyElement {
    div()
        .id(match change {
            Change::ResetSize => "lyric-menu-font-reset",
            Change::Smaller => "lyric-menu-font-smaller",
            Change::Larger => "lyric-menu-font-larger",
            _ => "lyric-menu-font-unknown",
        })
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .rounded(px(9.))
        .border_1()
        .border_color(p.border)
        .bg(p.control)
        .text_color(p.text)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .when(enabled && interactive, |d| {
            d.cursor_pointer()
                .hover(|d| d.bg(p.hover))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    save(cx, change);
                })
        })
        .when(!enabled, |d| d.opacity(0.42))
        .child(label)
        .into_any_element()
}
pub(super) fn content(
    cx: &App,
    interactive: bool,
    on_match: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static,
) -> Div {
    let model = cx.global::<SettingsGlobal>().model.read(cx);
    let s = model.interface.lyric_display_options();
    let zh = model.interface.language.starts_with("zh") || model.interface.language.is_empty();
    let p = Palette::from_app(cx);
    let label = |cn: &'static str, en: &'static str| if zh { cn } else { en };
    #[cfg(feature = "online_sources")]
    let match_enabled = crate::ui::library::lyric_match_host::match_available(cx);
    #[cfg(not(feature = "online_sources"))]
    let match_enabled = false;
    div().w_full().flex().flex_col().gap(px(8.)).p(px(14.))
        .child(div().id("lyric-menu-match").w_full().h(px(38.)).rounded(px(10.)).border_1()
            .border_color(p.action_border).bg(p.action).text_color(p.text)
            .flex().items_center().justify_center().text_size(px(14.)).font_weight(FontWeight::MEDIUM)
            .when(match_enabled && interactive,|d|d.cursor_pointer().hover(|d|d.bg(p.action_hover)).active(|d|d.bg(p.action_pressed)).on_click(on_match))
            .when(!match_enabled,|d|d.opacity(0.42).tooltip(crate::ui::components::tooltip::build_tooltip(
                SharedString::from(label("匹配歌词需先在设置 → 音源中启用对应音源；本地文件支持可写 FLAC／MP3",
                "Matching lyrics requires an active source in Settings -> Sources; local files must be writable FLAC or MP3.")))))
            .child(label("歌词匹配", "Match lyrics")))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
            .text_color(p.text).child(label("歌词显示", "Lyrics display")))
        .child(section(label("歌词对齐方式", "Alignment"),
            [(label("居左","Left"),"Left"),(label("居中","Center"),"Center"),(label("居右","Right"),"Right")], s.alignment, false, p, interactive))
        .child(section(label("当前行位置", "Current line"),
            [(label("偏上","Upper"),"Upper"),(label("居中","Center"),"Center"),(label("偏下","Lower"),"Lower")], s.anchor, true, p, interactive))
        .child(div().w_full().h(px(46.)).flex().flex_col().justify_between()
            .child(div().text_size(px(10.)).font_weight(FontWeight::MEDIUM).text_color(p.secondary)
                .child(format!("{}  {} px", label("字体大小","Font size"), s.text_size_px)))
            .child(div().w_full().flex().gap(px(6.))
                .child(font_button(label("重置","Reset"),Change::ResetSize,true,p,interactive))
                .child(font_button("A↓",Change::Smaller,s.text_size_px>16,p,interactive))
                .child(font_button("A↑",Change::Larger,s.text_size_px<48,p,interactive))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_uses_original_settings_bounds_and_values() {
        let mut s = InterfaceSettings::default();
        assert_eq!(s.lyrics_text_size, 28);
        for _ in 0..20 {
            apply(&mut s, Change::Smaller);
        }
        assert_eq!(s.lyrics_text_size, 16);
        assert!(!apply(&mut s, Change::Smaller));
        for _ in 0..30 {
            apply(&mut s, Change::Larger);
        }
        assert_eq!(s.lyrics_text_size, 48);
        assert!(!apply(&mut s, Change::Larger));
        assert!(apply(&mut s, Change::ResetSize));
        assert!(apply(&mut s, Change::Alignment("Right")));
        assert!(apply(&mut s, Change::Anchor("Lower")));
        assert!(!apply(&mut s, Change::Alignment("Unknown")));
        let o = s.lyric_display_options();
        assert_eq!(
            (o.text_size_px, o.alignment, o.anchor),
            (28, "Right", "Lower")
        );
    }
    #[test]
    fn popup_clamped_to_panel_at_all_sizes() {
        assert_eq!(placement(600., 500., 590., 490.), (262., 240., 330., 252.));
        assert_eq!(placement(200., 150., 100., 100.), (8., 8., 184., 134.));
        assert_eq!(placement(100., 100., -3., -4.), (8., 8., 84., 84.));
    }
}
