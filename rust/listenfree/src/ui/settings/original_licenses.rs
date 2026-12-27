//! Original platform_settings.cpp about.licenses: 760x580 read-only
//! selectable text dialog with a Close button. The formal source's known
//! packaged notices are embedded, so developer builds work without copying
//! files and the viewer never enumerates users' files.
use gpui::{App, AppContext, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowOptions, div, px, rgb, rgba};
use crate::ui::{components::button::{button, ButtonStyle}, library::track_editor::LyricsTextArea, theme::Theme};
use super::{listenfree_shell::is_dark_theme, listenfree_shell_layout::SettingsShellPalette};

const NOTICES: &[(&str, &str)] = &[
    ("rust/listenfree/LICENSE", include_str!("../../../LICENSE")),
    ("rust/listenfree/UPSTREAM.md", include_str!("../../../UPSTREAM.md")),
    ("rust/listenfree/assets/fonts/ATTRIBUTION.md", include_str!("../../../assets/fonts/ATTRIBUTION.md")),
    ("rust/listenfree/assets/fonts/LICENSE-Inter-OFL.txt", include_str!("../../../assets/fonts/LICENSE-Inter-OFL.txt")),
    ("rust/listenfree/assets/fonts/LICENSE-Lexend-OFL.txt", include_str!("../../../assets/fonts/LICENSE-Lexend-OFL.txt")),
    ("rust/listenfree/assets/fonts/LICENSE-RobotoMono-APACHE.txt", include_str!("../../../assets/fonts/LICENSE-RobotoMono-APACHE.txt")),
    ("rust/listenfree/assets/icons/LICENSE", include_str!("../../../assets/icons/LICENSE")),
    ("rust/listenfree/assets/icons/LICENSE-meliora-icons", include_str!("../../../assets/icons/LICENSE-meliora-icons")),
    ("rust/listenfree/assets/icons/ATTRIBUTION-ListenFree.md", include_str!("../../../assets/icons/ATTRIBUTION-ListenFree.md")),
    ("rust/listenfree/vendor/ATTRIBUTION.md", include_str!("../../../vendor/ATTRIBUTION.md")),
    ("rust/listenfree/vendor/image-trim/LICENSE-APACHE", include_str!("../../../vendor/image-trim/LICENSE-APACHE")),
    ("rust/listenfree/vendor/image-trim/LICENSE-MIT", include_str!("../../../vendor/image-trim/LICENSE-MIT")),
    ("rust/listenfree/vendor/gpui-unofficial-shim/LICENSE-APACHE", include_str!("../../../vendor/gpui-unofficial-shim/LICENSE-APACHE")),
    ("rust/listenfree/vendor/gpui-ce/LICENSE.md", include_str!("../../../vendor/gpui-ce/LICENSE.md")),
    ("rust/listenfree/vendor/gpui-ce-optics/README.md", include_str!("../../../vendor/gpui-ce-optics/README.md")),
    ("rust/listenfree/vendor/notices/folia/Folia-AGPL-3.0.txt", include_str!("../../../vendor/notices/folia/Folia-AGPL-3.0.txt")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/LICENSE", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/LICENSE")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/THIRD_PARTY_NOTICES.md", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/THIRD_PARTY_NOTICES.md")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/dicts/LICENSE", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/dicts/LICENSE")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/LICENSE-APACHE", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/LICENSE-APACHE")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/LICENSE-MIT", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/LICENSE-MIT")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/VENDOR_NOTES.md", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/src/rustc_hash/VENDOR_NOTES.md")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/src/zstd/LICENSE-RUZSTD", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/src/zstd/LICENSE-RUZSTD")),
    ("rust/listenfree/vendor/notices/opencc-fmmseg-0.13.3/src/zstd/NOTICE.md", include_str!("../../../vendor/notices/opencc-fmmseg-0.13.3/src/zstd/NOTICE.md")),
    ("docs/third-party/account-crypto/LICENSE-APACHE-a60eea817514.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-APACHE-a60eea817514.txt")),
    ("docs/third-party/account-crypto/LICENSE-APACHE-a9040321c371.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-APACHE-a9040321c371.txt")),
    ("docs/third-party/account-crypto/LICENSE-APACHE-cfc7749b96f6.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-APACHE-cfc7749b96f6.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-304b898acad7.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-304b898acad7.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-5c7bd92d1f09.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-5c7bd92d1f09.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-63af4bea227c.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-63af4bea227c.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-6485b8ed310d.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-6485b8ed310d.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-831e0f43ad0b.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-831e0f43ad0b.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-8c7516d4b27b.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-8c7516d4b27b.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-d5c22aa3118d.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-d5c22aa3118d.txt")),
    ("docs/third-party/account-crypto/LICENSE-MIT-f7e8ab639afe.txt", include_str!("../../../../../docs/third-party/account-crypto/LICENSE-MIT-f7e8ab639afe.txt")),
    ("docs/third-party/account-crypto/README.md", include_str!("../../../../../docs/third-party/account-crypto/README.md")),
    ("rust/sourcehost/DEPENDENCIES.md", include_str!("../../../../sourcehost/DEPENDENCIES.md")),
    ("docs/third-party/quick-xml-0.41.0-LICENSE-MIT.md", include_str!("../../../../../docs/third-party/quick-xml-0.41.0-LICENSE-MIT.md")),
];

fn license_text() -> String {
    let mut content = String::new();
    for (name, text) in NOTICES {
        if !content.is_empty() { content.push_str("\n\n────────────────────────\n\n"); }
        content.push_str(name); content.push_str("\n\n"); content.push_str(text);
    }
    content
}

pub(super) struct LicenseWindow {
    text: Entity<LyricsTextArea>,
    chinese: bool,
    focus_pending: bool,
}

pub(super) fn open(chinese: bool, cx: &mut App) {
    if let Some(handle) = cx.windows().into_iter().find_map(|w| w.downcast::<LicenseWindow>()) {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let bounds = WindowBounds::Windowed(gpui::Bounds::centered(None, gpui::size(px(760.), px(580.)), cx));
    let title = if chinese { "开源许可" } else { "Open source licenses" };
    if let Err(error) = cx.open_window(WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(gpui::size(px(340.), px(260.))),
        window_decorations: Some(WindowDecorations::Server),
        titlebar: Some(TitlebarOptions { title: Some(SharedString::from(title)), ..Default::default() }),
        ..Default::default()
    }, |_, cx| {
        let focus = cx.focus_handle();
        let text = LyricsTextArea::new(cx, focus, license_text(), true, false, 19.);
        cx.new(|_| LicenseWindow { text, chinese, focus_pending: true })
    }) {
        tracing::error!(?error, "could not open open-source license dialog");
    }
}

impl Render for LicenseWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = SettingsShellPalette::for_theme(is_dark_theme(cx.global::<Theme>()));
        self.text.update(cx, |text, _| {
            text.set_style_colors(palette.canvas_selected_rgba, Some(palette::IntoColor::into_color(rgb(palette.canvas_text_rgb))));
        });
        if self.focus_pending {
            self.focus_pending = false;
            self.text.read(cx).focus_handle().focus(window, cx);
        }
        div().size_full().flex().flex_col().gap(px(10.)).p(px(12.))
            .bg(rgb(palette.surface_rgb)).text_color(rgb(palette.canvas_text_rgb)).text_size(px(13.))
            .child(div().flex_shrink_0().text_size(px(11.)).text_color(rgb(palette.canvas_secondary_rgb))
                .child(if self.chinese { "以下为当前源码保留的许可声明，不代表已经完成全部依赖的分发许可核查。" } else { "Notices retained in the current source; this is not complete redistribution clearance." }))
            .child(div().flex_1().min_h(px(0.)).w_full().rounded(px(6.)).border_1()
                .border_color(rgba(palette.divider_rgba)).p(px(8.)).overflow_hidden().child(self.text.clone()))
            .child(div().flex().justify_end().child(button().style(ButtonStyle::Regular).id("close-licenses")
                .child(if self.chinese { "关闭" } else { "Close" }).on_click(|_, window, _| window.remove_window())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewer_preserves_actual_texts_and_opencc_and_crypto_notices() {
        let text = license_text();
        assert!(NOTICES.len() >= 30);
        for (name, contents) in NOTICES {
            assert!(!contents.trim().is_empty(), "{name}");
            assert!(text.contains(name));
            assert!(text.contains(contents));
        }
        assert!(text.contains("vendor/notices/opencc-fmmseg-0.13.3/dicts/LICENSE"));
        assert!(text.contains("docs/third-party/account-crypto/README.md"));
        assert!(text.contains("vendor/notices/folia/Folia-AGPL-3.0.txt"));
        assert!(text.contains("71c5705e89ead474c73c4e0ee6b209b7be69dca0"));
    }
}
