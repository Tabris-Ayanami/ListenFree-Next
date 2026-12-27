//! Original “从资料库移除”: user-confirmed index-only removal, not disk
//! deletion. The scanner revalidates the exact ID and location at commit.
use camino::Utf8PathBuf;
use gpui::{App, PromptButton, PromptLevel};
use meliora_core::toasts::{Toast, emit_toast};
use meliora_library::{scan::{LibraryRemovalResult, ScanInterface}, types::Track};
use meliora_settings::SettingsGlobal;

pub(crate) fn confirm(cx: &mut App, track: &Track) {
    let Ok(path) = Utf8PathBuf::try_from(track.location.clone()) else { return };
    if !path.is_absolute() || meliora_core::media::is_http_path(path.as_std_path()) { return; }
    let id = track.id;
    let title = track.title.0.to_string();
    cx.defer(move |cx| {
        let Some(main) = crate::ui::app::find_main_window(cx) else { return };
        let _ = main.update(cx, |_, window, cx| {
            let s = cx.global::<SettingsGlobal>().model.read(cx);
            let zh = s.interface.language.is_empty() || s.interface.language.starts_with("zh");
            let heading = if zh { "从资料库移除" } else { "Remove from library" };
            let detail = if zh {
                format!("将「{title}」从本地资料库移除？相关本地歌单及收藏中的歌曲引用会移除，音乐文件及当前播放队列不变。手动重新扫描可恢复资料库索引，但不会自动恢复已移除的歌单引用。")
            } else {
                format!("Remove “{title}” from the local library? Local playlist and liked-song references will be removed; the audio file and current playback queue are preserved. An explicit rescan restores its library entry, not removed playlist references.")
            };
            let reply = window.prompt(PromptLevel::Warning, heading, Some(&detail),
                &[PromptButton::cancel(if zh {"取消"} else {"Cancel"}),
                  PromptButton::new(if zh {"移除"} else {"Remove"})], cx);
            cx.spawn(async move |_, cx| {
                if !matches!(reply.await, Ok(1)) { return; }
                let request = cx.update(|cx| {
                    let busy = super::local_favorites::collection_mutation_busy(cx);
                    #[cfg(feature="online_sources")]
                    let busy = busy || super::mixed_catalog::collection_mutation_busy(cx)
                        || super::saved_catalog::collection_mutation_busy(cx);
                    if busy { return Err(LibraryRemovalResult::Busy); }
                    cx.global::<ScanInterface>().remove_from_library(id, path)
                });
                let result = match request {
                    Ok(mut result) => result.recv().await.unwrap_or(LibraryRemovalResult::Failed),
                    Err(error) => error,
                };
                match result {
                    LibraryRemovalResult::Removed => emit_toast(Toast::info(if zh {"已从资料库移除，音乐文件未删除。"} else {"Removed from library; music file unchanged."}.into())),
                    LibraryRemovalResult::Busy => emit_toast(Toast::info(if zh {"资料库正在扫描或维护，请稍后重试。"} else {"Library is busy; please try again."}.into())),
                    LibraryRemovalResult::Failed => emit_toast(Toast::error(if zh {"资料库已变化或移除失败，请刷新后重试。"} else {"Library changed or removal failed. Refresh and try again."}.into())),
                }
            }).detach();
        });
    });
}
