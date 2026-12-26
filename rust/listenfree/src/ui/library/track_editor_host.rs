//! Original QML SongContextMenu "编辑信息" → MusicEditorDialog host.
//! The editor is lazy, asynchronous and identity-bound; no disk I/O on UI.
use super::{
    track_editor::{TrackEditorDialog, model::{EditorCapabilities, EditorCommand, EditorTab, EditorDraft}},
    track_editor_io::{self, Snapshot},
};
use crate::ui::app::{MainWindow, find_main_window};
use cntp_i18n::tr;
use gpui::{App, AppContext, Context, Entity, WeakEntity};
use meliora_core::sync::RecoveredRwLock;
use crate::ui::models::{Models, PlaybackInfo};
use meliora_core::toasts::{Toast, emit_toast};
use meliora_library::{types::Track, scan::ScanInterface};
use std::sync::Arc;

pub(crate) fn open_track(cx: &mut App, track: &Track) {
    open_path(cx, track.id, track.location.clone());
}

pub(crate) fn open_path(cx: &mut App, id: i64, path: std::path::PathBuf) {
    // A context menu is itself inside a window update. Defer the next window
    // update until the menu has been dismissed.
    cx.defer(move |cx| {
        let Some(window) = find_main_window(cx) else {return};
        let _ = window.update(cx, |main, _, cx| {
            if main.track_editor.as_ref().is_some_and(|e| e.read(cx).session().is_open()) {
                return;
            }
            main.track_editor_generation = main.track_editor_generation.wrapping_add(1);
            let generation = main.track_editor_generation;
            cx.spawn(async move |weak, cx| {
                let result = meliora_core::RUNTIME.spawn_blocking(move || track_editor_io::read_track(id, &path)).await;
                let _ = weak.update(cx, |main, cx| {
                    if generation != main.track_editor_generation { return; }
                    match result {
                        Ok(Ok(snapshot)) => mount(main, snapshot, cx),
                        _ => emit_toast(Toast::error(tr!("LF_TRACK_EDITOR_READ_FAILED", "Could not read this local audio file's tags."))),
                    }
                });
            }).detach();
        });
    });
}

fn mount(main: &mut MainWindow, data: Snapshot, cx: &mut Context<MainWindow>) {
    let data = Arc::new(data);
    let captured = data.clone();
    let weak = cx.entity().downgrade();
    let mount_generation=main.track_editor_generation;
    let caps = EditorCapabilities { save: data.can_save, search_metadata:cfg!(feature="online_sources"), match_lyrics:data.can_save&&cfg!(feature="online_sources"), ..Default::default() };
    let selected_cover=std::rc::Rc::new(std::cell::RefCell::new(None::<Arc<super::metadata_artwork::StagedArtwork>>));
    let editor = TrackEditorDialog::new(cx, caps, move |command, generation, _, cx| {
        if matches!(command, EditorCommand::Close) {
            selected_cover.borrow_mut().take();
            let weak=weak.clone();
            cx.defer(move |cx| {let _=weak.update(cx,|main,cx|{if main.track_editor_generation==mount_generation{main.metadata_match=None;main.lyric_match=None;cx.notify();}});});
            restore_immersive_focus(cx);
            return;
        }
        #[cfg(feature="online_sources")]
        if let EditorCommand::SearchMetadata(draft)=&command {
            let draft=draft.clone();let weak=weak.clone();let captured=captured.clone();let chosen=selected_cover.clone();
            cx.defer(move |cx|{
                let _=weak.update(cx,|main,cx|{
                    if main.track_editor_generation!=mount_generation{return;}
                    let Some(editor)=main.track_editor.clone()else{return;};
                    if !editor.read(cx).session().is_open()||!editor.read(cx).session().draft().is_some_and(|d|d.matches_identity(draft.track_id,&draft.track_path)){return;}
                    main.metadata_match=Some(super::metadata_match_host::open(&editor,&captured,draft,chosen,cx));
                    cx.notify();
                });
            });
            return;
        }
        #[cfg(feature="online_sources")]
        if matches!(command,EditorCommand::MatchLyrics) {
            let weak=weak.clone();let duration=captured.duration_ms;
            cx.defer(move |cx|{
                let _=weak.update(cx,|main,cx|{
                    if main.track_editor_generation!=mount_generation{return;}
                    let Some(editor)=main.track_editor.clone()else{return;};
                    let Some(draft)=editor.read(cx).session().draft().cloned()else{return;};
                    if !editor.read(cx).session().is_open()||editor.read(cx).session().is_saving(){return;}
                    if main.lyric_match.as_ref().is_some_and(|m|m.read(cx).is_open()){return;}
                    main.lyric_match=Some(super::lyric_match_host::open(&editor,draft,duration,cx));
                    cx.notify();
                });
            });
            return;
        }
        if let EditorCommand::Save(draft) = command {
            let captured = captured.clone();
            let weak = weak.clone();
            let artwork=selected_cover.borrow().clone();
            let selected_state=selected_cover.clone();
            cx.defer(move |cx| {
                if let Some(main) = weak.upgrade() {
                    main.update(cx, |main, cx| {
                        if main.track_editor_generation!=mount_generation{return;}
                        let Some(editor) = main.track_editor.clone() else { return; };
                        if editor.read(cx).active_save_generation() != generation
                            || !editor.read(cx).session().is_saving() {
                            return;
                        }
                        save(&editor, captured, draft, generation, artwork, selected_state, cx);
                    });
                }
            });
        }
    });
    editor.update(cx, |view, cx| view.open_track(data.data.clone(), EditorTab::Basic, cx));
    main.metadata_match=None;
    main.lyric_match=None;
    main.track_editor = Some(editor);
    cx.notify();
}

fn save(
    editor: &Entity<TrackEditorDialog>, snapshot: Arc<Snapshot>, draft: EditorDraft,
    generation: u64, artwork:Option<Arc<super::metadata_artwork::StagedArtwork>>,
    selected_state:std::rc::Rc<std::cell::RefCell<Option<Arc<super::metadata_artwork::StagedArtwork>>>>, cx: &mut Context<MainWindow>,
) {
    let weak: WeakEntity<TrackEditorDialog> = editor.downgrade();
    let id = draft.track_id;
    let changed_artwork=draft.is_artwork_dirty();
    let path = draft.track_path.clone();
    let scan_path = camino::Utf8PathBuf::from(path.clone());
    cx.spawn(async move |_, cx| {
        let result = meliora_core::RUNTIME.spawn_blocking(move || {
            let result = track_editor_io::save_track_with_artwork(&snapshot, &draft, artwork.as_deref())?;
            let metadata = if result {
                load_saved_metadata(std::path::Path::new(&draft.track_path))
            } else { None };
            Ok::<_, anyhow::Error>((result, metadata))
        }).await;
        let _ = weak.update(cx, |editor, cx| {
            match result {
                Ok(Ok((changed, metadata))) => {
                    if changed&&changed_artwork {
                        crate::ui::components::managed_image::invalidate_local_artwork();
                        cx.refresh_windows();
                        let target=path.clone();
                        cx.defer(move|cx|{
                            let matches=cx.global::<PlaybackInfo>().current_track.read(cx).as_ref().is_some_and(|t|t.get_path()==std::path::Path::new(&target));
                            if matches {if let Some(window)=find_main_window(cx){let _=window.update(cx,|main,_,cx|main.immersive_view.update(cx,|v,cx|v.refresh_edited_artwork(cx)));}}
                        });
                    }
                    if let Some(metadata) = metadata {
                        refresh_live_metadata(std::path::Path::new(&path), metadata, cx);
                    }
                    if changed && id > 0 {
                        cx.global::<ScanInterface>().rescan_paths(vec![scan_path.clone()]);
                    }
                    if editor.finish_save_ok(id, &path, generation, cx) {
                        selected_state.borrow_mut().take();
                        emit_toast(Toast::success(tr!("LF_TRACK_EDITOR_SAVED", "Track information saved.")));
                        restore_immersive_focus(cx);
                    }
                }
                Ok(Err(err)) => {
                    // If source replacement succeeded but sidecar failed, rescan
                    // reflects the actual file. Always preserve the draft on error.
                    if id > 0 { cx.global::<ScanInterface>().rescan_paths(vec![scan_path]); }
                    editor.finish_save_err(id, &path, generation, err.to_string(), cx);
                }
                Err(_) => {
                    editor.finish_save_err(id, &path, generation, tr!("LF_TRACK_EDITOR_SAVE_FAILED", "Could not save tags. Reopen the file and try again.").to_string(), cx);
                }
            }
        });
    }).detach();
}


fn load_saved_metadata(path: &std::path::Path) -> Option<meliora_core::media::metadata::Metadata> {
    use meliora_core::media::{lookup_table::try_open_media, traits::MediaProviderFeatures};
    let mut stream = try_open_media(path, MediaProviderFeatures::PROVIDES_METADATA).ok()??;
    stream.start_playback().ok()?;
    let mut metadata = stream.read_metadata().ok()?;
    metadata.fill_from_filename(path);
    Some(metadata)
}

fn refresh_live_metadata(path: &std::path::Path, metadata: meliora_core::media::metadata::Metadata, cx: &mut App) {
    let queue = cx.global::<Models>().queue.read(cx).data.read_recovered().clone();
    for item in queue.iter().filter(|item| item.get_path() == path) {
        crate::ui::queue_metadata::refresh_local_tags(cx, item, &metadata);
    }
    let matches = cx.global::<PlaybackInfo>().current_track.read(cx).as_ref()
        .is_some_and(|track| track.get_path() == path);
    if matches {
        let model = cx.global::<Models>().metadata.clone();
        model.update(cx, |value, cx| { *value = metadata; cx.notify(); });
    }
}


fn restore_immersive_focus(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(window) = find_main_window(cx) {
            let _ = window.update(cx, |main, _, cx| {
                main.immersive_view.update(cx, |view, cx| view.restore_focus_after_editor(cx));
            });
        }
    });
}
