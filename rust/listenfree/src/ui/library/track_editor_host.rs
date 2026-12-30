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
use meliora_playback::{
    events::LocalEditReleaseToken,
    interface::{LocalEditHandoff, PlaybackInterface},
};
use std::{path::PathBuf, sync::Arc, time::Duration};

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

/// Current online track information is a real read-only snapshot, not a
/// local-file tag write or a guessed media path. Never display a temporary
/// signed playback URL or perform a second network request.
#[cfg(feature="online_sources")]
pub(crate) fn open_current_catalog_info(cx:&mut App) {
    let Some(item)=super::mixed_catalog::current_catalog(cx) else{return;};
    let id=(item.provider,item.id.clone());
    let sample_rate=*cx.global::<PlaybackInfo>().sample_rate.read(cx);
    let data=catalog_info_snapshot(item,sample_rate);
    cx.defer(move|cx|{if !super::mixed_catalog::current_catalog(cx).is_some_and(|i|(i.provider,i.id)==id){return;}
        let Some(window)=find_main_window(cx)else{return;};let _=window.update(cx,|main,_,cx|{
            if main.track_editor.as_ref().is_some_and(|e|e.read(cx).session().is_open()){return;}
            main.track_editor_generation=main.track_editor_generation.wrapping_add(1);
            let generation=main.track_editor_generation;let weak=cx.entity().downgrade();
            let editor=TrackEditorDialog::new(cx,EditorCapabilities::default(),move|command,_,_,cx|{if matches!(command,EditorCommand::Close){let weak=weak.clone();cx.defer(move|cx|{let _=weak.update(cx,|main,cx|{if main.track_editor_generation==generation{main.metadata_match=None;main.lyric_match=None;cx.notify();}});});restore_immersive_focus(cx);}});
            editor.update(cx,|view,cx|view.open_track(data,EditorTab::Basic,cx));main.metadata_match=None;main.lyric_match=None;main.track_editor=Some(editor);cx.notify();
        });
    });
}

#[cfg(feature="online_sources")]
fn catalog_info_snapshot(item:meliora_core::online_sources::catalog_search::CatalogItem,sample_rate:u32)->super::track_editor::model::TrackEditorData {
    use super::track_editor::model::{TrackEditorData,TrackEditorFields,TrackFileProperties};
    let duration=item.duration_ms.map(|ms|format!("{}:{:02}",ms/60000,(ms/1000)%60));
    TrackEditorData{id:0,path:format!("{}:{}",item.provider.id(),item.id),fields:TrackEditorFields{title:item.title,artist:item.artist,album:item.album,..Default::default()},artwork:None,properties:TrackFileProperties{duration,sample_rate:(sample_rate>0).then_some(sample_rate),..Default::default()}}
}
#[cfg(all(test,feature="online_sources"))]
#[test]
fn synthetic_catalog_information_does_not_invent_local_tags_or_expose_url() {
    use meliora_core::online_sources::catalog_search::{CatalogItem,CatalogCategory,CatalogProvider};
    let item=CatalogItem{source_fields:None,provider:CatalogProvider::Bilibili,category:CatalogCategory::Songs,id:"synthetic-part".into(),title:"Title".into(),artist:"Artist".into(),album:"Album".into(),album_id:None,duration_ms:Some(125000),count:None,artwork:Some("https://example.invalid/art?private-sentinel=1".into())};
    let data=catalog_info_snapshot(item,48000);assert_eq!(data.path,"bili:synthetic-part");assert_eq!(data.fields.title,"Title");assert_eq!(data.properties.duration.as_deref(),Some("2:05"));assert_eq!(data.properties.sample_rate,Some(48000));assert_eq!(data.properties.file_size,None);assert_eq!(data.properties.format,None);assert!(data.artwork.is_none());
}

fn mount(main: &mut MainWindow, data: Snapshot, cx: &mut Context<MainWindow>) {
    let data = Arc::new(data);
    let captured = data.clone();
    let weak = cx.entity().downgrade();
    let mount_generation=main.track_editor_generation;
    let caps = EditorCapabilities { save: data.can_save, search_metadata: data.can_save && cfg!(feature="online_sources"), match_lyrics: data.can_save && cfg!(feature="online_sources"), ..Default::default() };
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
    let handoff = cx
        .try_global::<PlaybackInterface>()
        .map(PlaybackInterface::local_edit_handoff);
    cx.spawn(async move |_, cx| {
        let result = meliora_core::RUNTIME.spawn_blocking(move || {
            let result = save_coordinated(&snapshot, &draft, artwork.as_deref(), handoff.as_ref())?;
            let metadata = if result {
                load_saved_metadata(std::path::Path::new(&draft.track_path))
            } else { None };
            Ok::<_, anyhow::Error>((result, metadata))
        }).await;
        let _ = weak.update(cx, |editor, cx| {
            match result {
                Ok(Ok((changed, metadata))) => {
                    if changed && changed_artwork {
                        crate::ui::components::managed_image::invalidate_local_artwork();
                        cx.refresh_windows();
                        let target = path.clone();
                        cx.defer(move |cx| {
                            let matches = cx
                                .global::<PlaybackInfo>()
                                .current_track
                                .read(cx)
                                .as_ref()
                                .is_some_and(|t| t.get_path() == std::path::Path::new(&target));
                            if matches
                                && let Some(window) = find_main_window(cx)
                            {
                                let _ = window.update(cx, |main, _, cx| {
                                    main.immersive_view
                                        .update(cx, |v, cx| v.refresh_edited_artwork(cx));
                                });
                            }
                            crate::ui::global_background::refresh_active(cx);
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


fn save_coordinated(
    snapshot: &Snapshot,
    draft: &EditorDraft,
    artwork: Option<&super::metadata_artwork::StagedArtwork>,
    handoff: Option<&LocalEditHandoff>,
) -> anyhow::Result<bool> {
    save_coordinated_with(
        snapshot,
        draft,
        artwork,
        40,
        Duration::from_millis(25),
        |path| match handoff {
            Some(coordinator) => coordinator.release_local_media_for_edit(path),
            None => Err(meliora_core::media::local_write_lease::WriteLeaseError::Busy.into()),
        },
        |path, expected_uid, position_ms, paused| {
            if let Some(coordinator) = handoff
                && let Err(err) =
                    coordinator.resume_local_media_after_edit(path, expected_uid, position_ms, paused)
            {
                tracing::warn!(%err, "failed to resume local media after track info edit");
            }
        },
    )
}

fn save_coordinated_with<Release, Resume>(
    snapshot: &Snapshot,
    draft: &EditorDraft,
    artwork: Option<&super::metadata_artwork::StagedArtwork>,
    retry_attempts: usize,
    retry_step: Duration,
    release: Release,
    resume: Resume,
) -> anyhow::Result<bool>
where
    Release: FnOnce(PathBuf) -> anyhow::Result<LocalEditReleaseToken>,
    Resume: FnOnce(PathBuf, Option<u64>, u64, bool),
{
    let Some(staged) = track_editor_io::stage_save(snapshot, draft, artwork, false)? else {
        return Ok(false);
    };
    // Fast path: 0 IPC if no decoder or preload currently holds the file.
    match track_editor_io::commit_staged(&staged) {
        Ok(()) => return Ok(true),
        Err(track_editor_io::CommitError::Other(err)) => return Err(err),
        Err(track_editor_io::CommitError::Busy) => {}
    }

    let target_path = PathBuf::from(&draft.track_path);
    let token = release(target_path.clone())?;

    struct ResumeGuard<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for ResumeGuard<F> {
        fn drop(&mut self) {
            if let Some(f) = self.0.take() {
                f();
            }
        }
    }

    let _resume_guard = if token.released_current {
        let resume_path = target_path;
        Some(ResumeGuard(Some(move || {
            resume(
                resume_path,
                token.expected_uid,
                token.position_ms,
                token.paused,
            );
        })))
    } else {
        None
    };

    let attempts = retry_attempts.max(1);
    let mut still_busy = true;
    for attempt in 0..attempts {
        match track_editor_io::commit_staged(&staged) {
            Ok(()) => {
                still_busy = false;
                break;
            }
            Err(track_editor_io::CommitError::Busy) => {
                if attempt + 1 < attempts && !retry_step.is_zero() {
                    std::thread::sleep(retry_step);
                }
            }
            Err(track_editor_io::CommitError::Other(err)) => {
                return Err(err);
            }
        }
    }
    if still_busy {
        return Err(meliora_core::media::local_write_lease::WriteLeaseError::Busy.into());
    }
    drop(staged);
    drop(_resume_guard);
    Ok(true)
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

#[cfg(test)]
mod coordinated_save_tests {
    use super::*;
    use crate::ui::library::track_editor::model::EditorField;
    use meliora_test_support::{TestDir, audio_fixtures::fixture};
    use std::cell::{Cell, RefCell};

    #[test]
    fn fast_path_commits_without_calling_release_or_resume() {
        let dir = TestDir::new("lf-coord-fast-path");
        let path = dir.join("fixture.flac");
        std::fs::write(&path, fixture("fixture.flac")).unwrap();
        let snap = track_editor_io::read_track(1, &path).unwrap();
        let mut draft = EditorDraft::from_data(&snap.data);
        draft.set_field(EditorField::Title, "Fast Path".into());

        let released = Cell::new(false);
        let resumed = Cell::new(false);
        let changed = save_coordinated_with(
            &snap,
            &draft,
            None,
            4,
            Duration::from_millis(5),
            |_| {
                released.set(true);
                Ok(LocalEditReleaseToken::default())
            },
            |_, _, _, _| resumed.set(true),
        )
        .unwrap();
        assert!(changed);
        assert!(!released.get(), "fast path must not invoke playback IPC");
        assert!(!resumed.get());
        assert_eq!(track_editor_io::read_track(1, &path).unwrap().data.fields.title, "Fast Path");
    }

    #[test]
    fn busy_preloaded_track_releases_and_commits_without_resuming() {
        let dir = TestDir::new("lf-coord-preloaded");
        let path = dir.join("fixture.flac");
        std::fs::write(&path, fixture("fixture.flac")).unwrap();
        let snap = track_editor_io::read_track(2, &path).unwrap();
        let mut draft = EditorDraft::from_data(&snap.data);
        draft.set_field(EditorField::Title, "Preloaded Saved".into());

        let lease = RefCell::new(meliora_core::media::local_write_lease::reader(&path).unwrap());
        let resumed = Cell::new(false);
        let changed = save_coordinated_with(
            &snap,
            &draft,
            None,
            4,
            Duration::from_millis(5),
            |_| {
                lease.borrow_mut().take();
                Ok(LocalEditReleaseToken::default())
            },
            |_, _, _, _| resumed.set(true),
        )
        .unwrap();
        assert!(changed);
        assert!(!resumed.get());
        assert_eq!(track_editor_io::read_track(2, &path).unwrap().data.fields.title, "Preloaded Saved");
    }

    #[test]
    fn busy_active_track_releases_commits_and_resumes_exact_state() {
        let dir = TestDir::new("lf-coord-active");
        let path = dir.join("fixture.flac");
        std::fs::write(&path, fixture("fixture.flac")).unwrap();
        let snap = track_editor_io::read_track(3, &path).unwrap();
        let mut draft = EditorDraft::from_data(&snap.data);
        draft.set_field(EditorField::Title, "Active Saved".into());

        let lease = RefCell::new(meliora_core::media::local_write_lease::reader(&path).unwrap());
        let resumed = RefCell::new(None);
        let changed = save_coordinated_with(
            &snap,
            &draft,
            None,
            4,
            Duration::from_millis(5),
            |_| {
                lease.borrow_mut().take();
                Ok(LocalEditReleaseToken {
                    released_current: true,
                    expected_uid: Some(77),
                    position_ms: 42_500,
                    paused: true,
                })
            },
            |p, uid, pos, paused| {
                *resumed.borrow_mut() = Some((p, uid, pos, paused));
            },
        )
        .unwrap();
        assert!(changed);
        assert_eq!(
            *resumed.borrow(),
            Some((path.clone(), Some(77), 42_500, true))
        );
        assert_eq!(track_editor_io::read_track(3, &path).unwrap().data.fields.title, "Active Saved");
    }

    #[test]
    fn busy_active_track_always_resumes_even_when_commit_fails() {
        let dir = TestDir::new("lf-coord-resume-on-error");
        let path = dir.join("fixture.flac");
        std::fs::write(&path, fixture("fixture.flac")).unwrap();
        let snap = track_editor_io::read_track(4, &path).unwrap();
        let mut draft = EditorDraft::from_data(&snap.data);
        draft.set_field(EditorField::Title, "Still Busy".into());

        // Keep the external read lease held so commit exhausts retries and errors.
        let _external_lease = meliora_core::media::local_write_lease::reader(&path).unwrap();
        let resumed = RefCell::new(None);
        let err = save_coordinated_with(
            &snap,
            &draft,
            None,
            3,
            Duration::from_millis(5),
            |_| {
                Ok(LocalEditReleaseToken {
                    released_current: true,
                    expected_uid: Some(88),
                    position_ms: 12_345,
                    paused: false,
                })
            },
            |p, uid, pos, paused| {
                *resumed.borrow_mut() = Some((p, uid, pos, paused));
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("decoded or preloaded"), "{err}");
        assert_eq!(
            *resumed.borrow(),
            Some((path, Some(88), 12_345, false)),
            "active track must always resume even when commit fails"
        );
    }
}
