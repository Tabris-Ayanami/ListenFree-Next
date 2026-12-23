use gpui::{App, KeyBinding, KeyBindingContextPredicate};
use serde::Deserialize;
use std::rc::Rc;

const DEFAULT_KEYBINDS: &str = include_str!("../../../assets/keybinds.json");

#[derive(Deserialize)]
struct KeymapFile {
    bindings: Vec<KeymapEntry>,
}

#[derive(Deserialize)]
struct KeymapEntry {
    key: String,
    action: String,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    platform: Option<Platform>,
}

#[derive(Deserialize, Clone, Copy)]
enum Platform {
    #[serde(rename = "macos")]
    Macos,
    #[serde(rename = "linux")]
    Linux,
    #[serde(rename = "windows")]
    Windows,
    #[serde(rename = "!macos")]
    NotMacos,
    #[serde(rename = "!linux")]
    NotLinux,
    #[serde(rename = "!windows")]
    NotWindows,
}

impl Platform {
    fn matches(self) -> bool {
        match self {
            Self::Macos => cfg!(target_os = "macos"),
            Self::Linux => cfg!(target_os = "linux"),
            Self::Windows => cfg!(target_os = "windows"),
            Self::NotMacos => !cfg!(target_os = "macos"),
            Self::NotLinux => !cfg!(target_os = "linux"),
            Self::NotWindows => !cfg!(target_os = "windows"),
        }
    }
}

fn parse_default_keybinds() -> KeymapFile {
    serde_json::from_str(DEFAULT_KEYBINDS).expect("default keybinds JSON must parse")
}

pub fn load_default_keymap(cx: &mut App) {
    let file = parse_default_keybinds();

    let bindings: Vec<KeyBinding> = file
        .bindings
        .into_iter()
        .filter(|e| e.platform.is_none_or(Platform::matches))
        // These five ListenFree actions are now dispatched by their persisted
        // original settings. Keep unrelated widget/local editing bindings.
        .filter(|e| !matches!(e.action.as_str(),
            "player::Next" | "player::Previous" | "player::PlayPause" | "meliora::Search" |
            "library::EscapeBack") && !(e.action == "player::ToggleImmersive" && e.key == "escape")
            && !(e.action == "meliora::CloseWindow" && e.key == "escape"))
        .filter_map(|e| {
            let action = match cx.build_action(&e.action, None) {
                Ok(action) => action,
                Err(err) => {
                    tracing::debug!("skipping unbuilt keymap action {}: {err}", e.action);
                    return None;
                }
            };
            // context 解析失败丢弃整个绑定（与上面 action 分支的 Err→None 同向）：
            // None 谓词等于「所有上下文都匹配」，留着会把视图限定键放大成全局热键。
            let context = e.context.as_deref().map_or_else(|| "!ListenFreeShortcutCapture".to_owned(), |ctx| format!("({ctx}) && !ListenFreeShortcutCapture"));
            let context_predicate = match Some(context.as_str()) {
                None => None,
                Some(ctx) => match KeyBindingContextPredicate::parse(ctx) {
                    Ok(predicate) => Some(Rc::new(predicate)),
                    Err(err) => {
                        tracing::warn!("invalid context {:?}: {err}", ctx);
                        return None;
                    }
                },
            };
            KeyBinding::load(
                &e.key,
                action,
                context_predicate,
                false,
                None,
                &gpui::DummyKeyboardMapper,
            )
            .map_err(|err| tracing::warn!("invalid key {:?}: {err}", e.key))
            .ok()
        })
        .collect();

    cx.bind_keys(bindings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keybinds_json_parses() {
        let file = parse_default_keybinds();
        assert!(!file.bindings.is_empty());
    }

    #[test]
    fn platform_filter_covers_all_entries() {
        let file = parse_default_keybinds();
        let filtered: Vec<_> = file
            .bindings
            .iter()
            .filter(|e| e.platform.is_none_or(Platform::matches))
            .collect();
        assert!(
            !filtered.is_empty(),
            "no keybindings match the current platform"
        );
    }
}
