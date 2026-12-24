//! Original ListenFree AppTheme.fontFamily / SettingsPage.qml local font list.
//! No fonts are downloaded or fabricated. The platform's actual font catalog
//! is used rather than TextSystem::all_font_names (which adds fallback names).
use gpui::{App, Global, PlatformTextSystem, SharedString};
use meliora_settings::SettingsGlobal;
use std::{cell::OnceCell, sync::Arc};

pub const SYSTEM_DEFAULT: &str = "SystemDefault";
const GPUI_SYSTEM_FONT: &str = ".SystemUIFont";

pub struct UiFontCatalog {
    platform: Arc<dyn PlatformTextSystem>,
    families: OnceCell<Vec<SharedString>>,
}
impl Global for UiFontCatalog {}
impl UiFontCatalog {
    pub fn new(platform: Arc<dyn PlatformTextSystem>) -> Self {
        Self {
            platform,
            families: OnceCell::new(),
        }
    }
    /// Enumerate lazily, once, instead of doing font collection work every
    /// settings repaint or on the ordinary system-default startup path.
    pub fn families(&self) -> &[SharedString] {
        self.families
            .get_or_init(|| normalize(self.platform.all_font_names()))
            .as_slice()
    }
    pub fn is_choice(&self, requested: &str) -> bool {
        requested == SYSTEM_DEFAULT
            || self
                .families()
                .binary_search_by(|s| s.as_ref().cmp(requested))
                .is_ok()
    }
    pub fn selected(&self, requested: &str) -> SharedString {
        if requested == SYSTEM_DEFAULT || requested.is_empty() {
            return SharedString::from(SYSTEM_DEFAULT);
        }
        self.families()
            .binary_search_by(|s| s.as_ref().cmp(requested))
            .ok()
            .map(|index| self.families()[index].clone())
            .unwrap_or_else(|| SharedString::from(SYSTEM_DEFAULT))
    }
}

fn normalize(names: Vec<String>) -> Vec<SharedString> {
    let mut names: Vec<_> = names
        .into_iter()
        .filter(|name| {
            !name.trim().is_empty() && name != SYSTEM_DEFAULT && name != GPUI_SYSTEM_FONT
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().map(SharedString::from).collect()
}

/// SystemDefault resolves through GPUI's native system UI alias. A persisted
/// font missing on this machine (e.g. moved portable profile) uses the same
/// fallback without pretending it is installed or rewriting the stored value.
pub fn family(cx: &App) -> SharedString {
    let requested = cx
        .try_global::<SettingsGlobal>()
        .map(|g| g.model.read(cx).interface.font_family.as_str())
        .unwrap_or(SYSTEM_DEFAULT);
    if requested.is_empty() || requested == SYSTEM_DEFAULT {
        return SharedString::from(GPUI_SYSTEM_FONT);
    }
    match cx
        .try_global::<UiFontCatalog>()
        .map(|catalog| catalog.selected(requested))
    {
        Some(selected) if selected.as_ref() != SYSTEM_DEFAULT => selected,
        _ => SharedString::from(GPUI_SYSTEM_FONT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_retains_real_exact_family_names_only_once() {
        let input = vec![
            "Noto Sans CJK SC",
            "",
            ".SystemUIFont",
            "SystemDefault",
            "游ゴシック",
            "Noto Sans CJK SC",
            "Arial",
        ];
        let normalized = normalize(input.into_iter().map(str::to_owned).collect());
        let values: Vec<_> = normalized.iter().map(|v| v.as_ref()).collect();
        assert_eq!(values, ["Arial", "Noto Sans CJK SC", "游ゴシック"]);
    }
}
