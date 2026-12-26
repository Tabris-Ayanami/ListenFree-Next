//! Original ScrollPosition.qml: persist browse offsets after 250ms of
//! movement, independently from queue/session and the five-minute app-data
//! checkpoint. No query, media path, or online credential enters this file.
use gpui::{App, Global};
use meliora_settings::SettingsGlobal;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::{Duration, Instant},
};

type Offsets = HashMap<String, f32>;
const LIMIT: u64 = 8 * 1024 * 1024;
const DEBOUNCE: Duration = Duration::from_millis(250);
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    offsets: Offsets,
}

pub(super) fn path_for(app_data: &Path) -> PathBuf {
    app_data.with_file_name("library-scroll.json")
}
fn sanitize(offsets: Offsets) -> Offsets {
    offsets.into_iter().filter(|(key, value)| {
        value.is_finite() && super::library::valid_persisted_scroll_key(key)
    }).collect()
}

pub(super) fn load(path: &Path) -> Option<Offsets> {
    let meta=fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len()>LIMIT {return None;}
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()&0x400!=0 {return None;}
    }
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT {return None;}
    let mut bytes = Vec::new();
    file.take(LIMIT+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {return None;}
    let doc: Document = serde_json::from_slice(&bytes).ok()?;
    (doc.version==1).then(||sanitize(doc.offsets))
}

/// Serialize all asynchronous saves under one lock. Revision ordering,
/// rather than worker scheduling order, chooses the last durable snapshot.
struct Writer {
    path: PathBuf,
    generation: u64,
    last: Option<Offsets>,
}
impl Writer {
    fn write(&mut self, generation: u64, offsets: Offsets) -> io::Result<bool> {
        if generation < self.generation {return Ok(false);}
        self.generation = generation;
        let offsets = sanitize(offsets);
        if self.last.as_ref()==Some(&offsets) {return Ok(false);}
        let bytes=serde_json::to_vec(&Document {version:1,offsets:offsets.clone()})?;
        if bytes.len() as u64>LIMIT {
            return Err(io::Error::other("browse checkpoint exceeds bound"));
        }
        // Unique, same-directory temporary, never truncate a preexisting
        // file. Atomic replacement preserves the last valid checkpoint.
        let tmp=self.path.with_file_name(format!(".library-scroll-{}-{}.tmp",
            std::process::id(),TEMP_ID.fetch_add(1,Ordering::Relaxed)));
        // If create_new fails, the existing name was never ours to remove.
        let mut file=OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let result=(|| {
            use std::io::Write;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp,&self.path)
        })();
        if result.is_err() {let _=fs::remove_file(&tmp);}
        result?;
        self.last=Some(offsets);
        Ok(true)
    }
}

struct Checkpoint {
    writer: Arc<Mutex<Writer>>,
    generation: u64,
    deadline: Instant,
    worker_running: bool,
    closed: bool,
}
impl Global for Checkpoint {}

pub(super) fn setup(cx:&mut App, app_data:&Path) {
    cx.set_global(Checkpoint {writer:Arc::new(Mutex::new(Writer {
        path:path_for(app_data),generation:0,last:None,
    })),generation:0,deadline:Instant::now(),worker_running:false,closed:false});
    let settings=cx.global::<SettingsGlobal>().model.clone();
    let mut remember=settings.read(cx).interface.remember_scroll_position;
    cx.observe(&settings,move |settings,cx|{
        let enabled=settings.read(cx).interface.remember_scroll_position;
        if enabled!=remember {
            remember=enabled;
            schedule_impl(cx,true); // disabling writes an empty snapshot
        }
    }).detach();
}

pub(super) struct WriteTicket {
    writer: Arc<Mutex<Writer>>,
    generation: u64,
    offsets: Offsets,
}
impl WriteTicket {
    pub(super) fn execute(self) {
        if let Err(error)=self.writer.lock().unwrap_or_else(|p|p.into_inner())
            .write(self.generation,self.offsets) {
            tracing::warn!(%error,"could not save browse position");
        }
    }
}

pub(super) fn schedule(cx:&mut App) {
    schedule_impl(cx,false);
}
fn schedule_impl(cx:&mut App, force:bool) {
    if !cx.has_global::<Checkpoint>() || (!force && !cx.global::<SettingsGlobal>()
        .model.read(cx).interface.remember_scroll_position) {return;}
    {
        let state=cx.global_mut::<Checkpoint>();
        if state.closed {return;}
        state.generation=state.generation.saturating_add(1);
        state.deadline=Instant::now()+DEBOUNCE;
        // A long touchpad/scrollbar burst only updates one deadline.
        // No per-event timer allocation, I/O, or scroll-map clone.
        if state.worker_running {return;}
        state.worker_running=true;
    }
    enum Wake {Wait(Duration), Save(WriteTicket), Stop}
    cx.spawn(async move |cx|{
        let mut delay=DEBOUNCE;
        loop {
            cx.background_executor().timer(delay).await;
            let event=cx.update(|cx|{
                let state=cx.global_mut::<Checkpoint>();
                if state.closed {return Wake::Stop;}
                let remaining=state.deadline.saturating_duration_since(Instant::now());
                if !remaining.is_zero() {return Wake::Wait(remaining);}
                state.worker_running=false;
                let writer=state.writer.clone();
                let generation=state.generation;
                Wake::Save(WriteTicket {writer,generation,
                    offsets:super::library::capture_library_scroll(cx)})
            });
            match event {
                Wake::Wait(remaining)=>delay=remaining,
                Wake::Save(ticket)=>{
                    cx.background_executor().spawn(async move {ticket.execute()}).detach();
                    break;
                }
                Wake::Stop=>break,
            }
        }
    }).detach();
}

/// Final authoritative snapshot before the GUI is unloaded or exits.
pub(super) fn finish(cx:&mut App, offsets:Offsets)->Option<WriteTicket>{
    if !cx.has_global::<Checkpoint>() {return None;}
    let state=cx.global_mut::<Checkpoint>();
    state.generation=state.generation.saturating_add(1);
    state.closed=true;
    Some(WriteTicket {writer:state.writer.clone(),generation:state.generation,offsets})
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::TestDir;
    #[test]
    fn newer_snapshot_wins_and_identical_positions_do_not_write() {
        let dir=TestDir::new("lf-scroll-checkpoint");
        let path=dir.join("library-scroll.json");
        let mut writer=Writer {path:path.clone(),generation:0,last:None};
        let newer=HashMap::from([("songs".into(),1248.),("playlist/25".into(),-320.)]);
        assert!(writer.write(3,newer.clone()).unwrap());
        assert!(!writer.write(2,HashMap::from([("songs".into(),0.)])).unwrap());
        assert!(!writer.write(4,newer.clone()).unwrap());
        assert_eq!(load(&path),Some(newer));
        assert!(writer.write(5,HashMap::new()).unwrap());
        assert_eq!(load(&path),Some(HashMap::new()));
    }
    #[test]
    fn checkpoint_overrides_older_app_data_including_explicit_empty() {
        let dir=TestDir::new("lf-scroll-appdata");
        let app_data=dir.join("app_data.json");
        let storage=super::super::storage::Storage::new(app_data.clone());
        let mut old=super::super::storage::StorageData::default();
        old.library_scroll_offsets=HashMap::from([("songs".into(),100.)]);
        storage.save(&old);
        let path=path_for(&app_data);
        let mut writer=Writer{path:path.clone(),generation:0,last:None};
        assert_eq!(storage.load_or_default().library_scroll_offsets,old.library_scroll_offsets);
        let newer=HashMap::from([("songs".into(),640.)]);
        writer.write(1,newer.clone()).unwrap();
        assert_eq!(storage.load_or_default().library_scroll_offsets,newer);
        writer.write(2,HashMap::new()).unwrap();
        assert!(storage.load_or_default().library_scroll_offsets.is_empty());
        fs::write(&path,b"invalid").unwrap();
        assert_eq!(storage.load_or_default().library_scroll_offsets,old.library_scroll_offsets);
    }
    #[test]
    fn invalid_or_private_keys_and_nonfinite_values_never_enter_checkpoint() {
        let dir=TestDir::new("lf-scroll-checkpoint-keys");
        let path=dir.join("library-scroll.json");
        let mut writer=Writer {path:path.clone(),generation:0,last:None};
        writer.write(1,HashMap::from([
            ("album/42".into(),12.), ("album-flow".into(),4.),
            ("artists".into(),f32::NAN), ("search/private query".into(),9.),
            ("https://example.invalid/private".into(),5.),
            ("online-detail/private-source".into(),5.),
            ("online-search/songs".into(),88.),
            (format!("online-detail/{}","a".repeat(64)),105.),
        ])).unwrap();
        assert_eq!(load(&path),Some(HashMap::from([("album/42".into(),12.),("album-flow".into(),4.),
            ("online-search/songs".into(),88.),(format!("online-detail/{}","a".repeat(64)),105.)])));
        fs::write(&path,b"{truncated").unwrap();
        assert!(load(&path).is_none());
    }
}
