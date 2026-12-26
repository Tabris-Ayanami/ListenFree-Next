//! User-initiated saving of already-authorized audio. Never uses the legacy
//! ambient HTTP client or shared playback cache. A temporary file stays in
//! the explicitly selected folder until transport, audio format and current
//! authority have all been verified. No signed URL is returned or persisted.
use super::{download::STREAM_IO_TIMEOUT, http_source::MediaAccess};
use lofty::{file::FileType, probe::Probe};
use rand::TryRngCore;
use std::{
    fs::{self, File, OpenOptions}, io, path::{Path, PathBuf}, time::Duration,
    sync::{Arc,Mutex},
};
use tokio::{io::AsyncWriteExt, sync::watch};
use url::Url;

const MAX_AUDIO_BYTES: u64 = 1024 * 1024 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExistingPolicy { Skip, AutoRename, Overwrite }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioFormat { Flac, Mp3, M4a, Wav, Ogg, Opus, Aac, Aiff }
impl AudioFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Flac => "flac", Self::Mp3 => "mp3", Self::M4a => "m4a",
            Self::Wav => "wav", Self::Ogg => "ogg", Self::Opus => "opus",
            Self::Aac => "aac", Self::Aiff => "aiff",
        }
    }
    fn probe(file: &Path) -> Result<Self, DownloadError> {
        let probe = Probe::new(open_checked(file,false,false).map_err(|_| DownloadError::InvalidAudio)?)
            .guess_file_type().map_err(|_| DownloadError::InvalidAudio)?;
        match probe.file_type() {
            Some(FileType::Flac) => Ok(Self::Flac), Some(FileType::Mpeg) => Ok(Self::Mp3),
            Some(FileType::Mp4) => Ok(Self::M4a), Some(FileType::Wav) => Ok(Self::Wav),
            Some(FileType::Vorbis) => Ok(Self::Ogg), Some(FileType::Opus) => Ok(Self::Opus),
            Some(FileType::Aac) => Ok(Self::Aac), Some(FileType::Aiff) => Ok(Self::Aiff),
            _ => Err(DownloadError::InvalidAudio),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DownloadProgress { pub received: u64, pub total: Option<u64> }
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DownloadError {
    #[error("Media authorization is unavailable or revoked")] Denied,
    #[error("Download paused or cancelled")] Cancelled,
    #[error("Network response was rejected or incomplete")] Network,
    #[error("The response is not a supported audio file")] InvalidAudio,
    #[error("Audio file exceeds the supported download size")] Size,
    #[error("Cannot safely write the selected folder or file")] File,
    #[error("The existing file is busy or changed")] Conflict,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadResult { Saved(PathBuf), Skipped(PathBuf) }

/// Only owner-created staging files may be removed by the guard. Keep the
/// canonical directory and randomized exclusive file name separate from
/// provider URLs; never accept a path returned by a source.
struct Stage { path: PathBuf, root: PathBuf, published: bool, retained: bool }
impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published && !self.retained && self.root.canonicalize().ok().as_ref() == Some(&self.root) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn ordinary(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() { return false; }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    true
}
// Open only an ordinary file, never a symlink/reparse point supplied by
// another process. Verify its metadata again through the actual handle.
fn open_checked(path:&Path,write:bool,append:bool)->io::Result<File>{
    let before=fs::symlink_metadata(path)?;
    if !before.is_file()||!ordinary(&before){return Err(io::Error::other("unsafe staged file"));}
    let mut options=OpenOptions::new();
    options.read(true).write(write).append(append);
    #[cfg(windows)]{
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    #[cfg(target_os="linux")]{
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000); // O_NOFOLLOW
    }
    #[cfg(target_os="macos")]{
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x100); // O_NOFOLLOW
    }
    let file=options.open(path)?;
    let after=file.metadata()?;
    if !after.is_file()||!ordinary(&after)||before.len()!=after.len(){
        return Err(io::Error::other("staged file changed"));
    }
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if before.dev()!=after.dev()||before.ino()!=after.ino(){return Err(io::Error::other("staged file replaced"));}
    }
    Ok(file)
}
fn ensure_root(root: &Path) -> Result<(), DownloadError> {
    if root.canonicalize().ok().as_deref() != Some(root) ||
        !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && ordinary(&m)) {
        return Err(DownloadError::File);
    }
    Ok(())
}
fn stage_file(folder: &Path) -> Result<(Stage, File), DownloadError> {
    if !folder.is_absolute() { return Err(DownloadError::File); }
    fs::create_dir_all(folder).map_err(|_| DownloadError::File)?;
    let root = folder.canonicalize().map_err(|_| DownloadError::File)?;
    ensure_root(&root)?;
    let mut nonce = [0u8; 16];
    rand::rngs::OsRng.try_fill_bytes(&mut nonce).map_err(|_| DownloadError::File)?;
    let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let path = root.join(format!(".listenfree-{nonce}.part"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).map_err(|_| DownloadError::File)?;
    Ok((Stage { path, root, published: false, retained: false }, file))
}
fn active(access: &MediaAccess, cancel: &watch::Receiver<bool>) -> Result<(), DownloadError> {
    if *cancel.borrow() { return Err(DownloadError::Cancelled); }
    if !access.can_resolve_queue_marker() || !access.is_authorized() {
        return Err(DownloadError::Denied);
    }
    Ok(())
}
async fn wait_cancel(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow_and_update() { return; }
        if cancel.changed().await.is_err() { return; }
    }
}

/// Original Skip policy: if an existing file already has the exact requested
/// format, do not resolve a remote URL or transfer audio at all. Bilibili
/// automatic format selection is checked after the actual response.
pub fn existing_download(folder:&Path,stem:&str,format:AudioFormat)->Option<PathBuf>{
    let root=folder.canonicalize().ok()?;
    ensure_root(&root).ok()?;
    let path=root.join(format!("{}.{}",super::download::sanitize_filename(stem),format.extension()));
    (AudioFormat::probe(&path).ok()==Some(format)).then_some(path)
}

/// Verified staged audio. Retains the same revocable grant for finalization.
/// Callers may embed permitted metadata into its private file before commit.
/// Drop always removes incomplete staging data.
pub struct PreparedDownload {
    stage: Stage,
    access: MediaAccess,
    format: AudioFormat,
    received: u64,
}
impl PreparedDownload {
    pub fn format(&self) -> AudioFormat { self.format }
    pub fn received(&self) -> u64 { self.received }
    pub fn stage_path(&self) -> &Path { &self.stage.path }
    pub fn authorized(&self) -> bool { self.access.is_authorized() }
    pub fn existing_regular(&self,stem:&str)->bool {
        let name=format!("{}.{}",super::download::sanitize_filename(stem),self.format.extension());
        fs::symlink_metadata(self.stage.root.join(name)).is_ok_and(|m|m.is_file()&&ordinary(&m))
    }
    /// Metadata is written to a second private stage. If a tagger cannot
    /// round-trip the result, preserve the exact original downloaded bytes.
    /// Never modify the existing user file or transcode the audio stream.
    pub fn try_embed(
        &mut self,title:&str,artist:Option<&str>,album:Option<&str>,
        lyric:Option<&str>,cover:Option<&[u8]>,cancel:&watch::Receiver<bool>,
    )->Result<(),DownloadError>{
        use lofty::{config::WriteOptions,file::TaggedFileExt,picture::{Picture,PictureType},
            prelude::{Accessor,ItemKey},tag::{Tag,TagExt}};
        active(&self.access,cancel)?;
        let (stage,mut output)=stage_file(&self.stage.root)?;
        io::copy(&mut open_checked(&self.stage.path,false,false).map_err(|_|DownloadError::File)?,&mut output).map_err(|_|DownloadError::File)?;
        output.sync_all().map_err(|_|DownloadError::File)?;drop(output);
        active(&self.access,cancel)?;
        let read=|path:&Path|->Result<lofty::file::TaggedFile,DownloadError>{
            Probe::new(open_checked(path,false,false).map_err(|_|DownloadError::InvalidAudio)?)
                .guess_file_type().map_err(|_|DownloadError::InvalidAudio)?
                .read().map_err(|_|DownloadError::InvalidAudio)
        };
        let mut tagged=read(&stage.path)?;
        let tag_type=tagged.primary_tag_type();
        if tagged.primary_tag().is_none(){tagged.insert_tag(Tag::new(tag_type));}
        let tag=tagged.primary_tag_mut().ok_or(DownloadError::InvalidAudio)?;
        if !title.is_empty(){tag.set_title(title.to_owned());}
        if let Some(artist)=artist.filter(|s|!s.is_empty()){tag.set_artist(artist.to_owned());}
        if let Some(album)=album.filter(|s|!s.is_empty()){tag.set_album(album.to_owned());}
        if let Some(lyric)=lyric.filter(|s|!s.is_empty()){
            if !tag.insert_text(ItemKey::UnsyncLyrics,lyric.to_owned()){return Err(DownloadError::InvalidAudio);}
        }
        if let Some(bytes)=cover {
            let decoded=super::decode_image_limited(bytes).map_err(|_|DownloadError::InvalidAudio)?;
            // Preserve verified JPEG/PNG bytes; other formats use lossless PNG
            // at the bounded artwork size. No changes to audio samples.
            let format=image::guess_format(bytes).map_err(|_|DownloadError::InvalidAudio)?;
            let converted;
            let data=if matches!(format,image::ImageFormat::Png|image::ImageFormat::Jpeg){bytes}else{
                let mut out=io::Cursor::new(Vec::new());
                decoded.thumbnail(1600,1600).write_to(&mut out,image::ImageFormat::Png).map_err(|_|DownloadError::InvalidAudio)?;
                converted=out.into_inner();&converted
            };
            let mut pic=Picture::from_reader(&mut io::Cursor::new(data)).map_err(|_|DownloadError::InvalidAudio)?;
            pic.set_pic_type(PictureType::CoverFront);
            tag.remove_picture_type(PictureType::CoverFront);tag.push_picture(pic);
        }
        let expected=tag.clone();
        let mut file=open_checked(&stage.path,true,false).map_err(|_|DownloadError::File)?;
        tag.save_to(&mut file,WriteOptions::default()).map_err(|_|DownloadError::InvalidAudio)?;
        file.sync_all().map_err(|_|DownloadError::File)?;drop(file);
        let checked=read(&stage.path)?;
        let actual=checked.primary_tag().ok_or(DownloadError::InvalidAudio)?;
        if actual.title()!=expected.title()||actual.artist()!=expected.artist()||actual.album()!=expected.album()
            || actual.get_string(ItemKey::UnsyncLyrics)!=expected.get_string(ItemKey::UnsyncLyrics)
            || actual.pictures()!=expected.pictures()||AudioFormat::probe(&stage.path)?!=self.format {
            return Err(DownloadError::InvalidAudio);
        }
        active(&self.access,cancel)?;
        self.stage=stage;
        Ok(())
    }
    pub fn commit(mut self, stem: &str, policy: ExistingPolicy, cancel: &watch::Receiver<bool>)
        -> Result<DownloadResult, DownloadError> {
        active(&self.access, cancel)?;
        ensure_root(&self.stage.root)?;
        if !fs::symlink_metadata(&self.stage.path).is_ok_and(|m| ordinary(&m) && m.is_file()) {
            return Err(DownloadError::File);
        }
        // Tag writing may have changed length. Flush before publishing.
        open_checked(&self.stage.path,true,false).and_then(|f| f.sync_all()).map_err(|_| DownloadError::File)?;
        let stem = super::download::sanitize_filename(stem);
        let extension = self.format.extension();
        for n in 1..=10000 {
            active(&self.access, cancel)?;
            let name = if n == 1 { format!("{stem}.{extension}") } else { format!("{stem} ({n}).{extension}") };
            let path = self.stage.root.join(name);
            ensure_root(&self.stage.root)?;
            match fs::symlink_metadata(&path) {
                Ok(meta) if ordinary(&meta) && meta.is_file() => match policy {
                    ExistingPolicy::Skip => return Ok(DownloadResult::Skipped(path)),
                    ExistingPolicy::AutoRename => continue,
                    ExistingPolicy::Overwrite => {
                        let _lease = super::local_write_lease::try_writer(&path).map_err(|_| DownloadError::Conflict)?;
                        active(&self.access, cancel)?;
                        ensure_root(&self.stage.root)?;
                        if !fs::symlink_metadata(&path).is_ok_and(|m| ordinary(&m) && m.is_file()) {
                            return Err(DownloadError::Conflict);
                        }
                        // Rename replaces the path itself, not a symlink target.
                        fs::rename(&self.stage.path, &path).map_err(|_| DownloadError::Conflict)?;
                        self.stage.published = true;
                        return Ok(DownloadResult::Saved(path));
                    }
                },
                Ok(_) if policy == ExistingPolicy::AutoRename => continue,
                Ok(_) => return Err(DownloadError::Conflict),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    match move_new(&self.stage.path, &path) {
                        Ok(()) => { self.stage.published = true; return Ok(DownloadResult::Saved(path)); }
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                            if policy == ExistingPolicy::AutoRename { continue; }
                            // Do not overwrite a concurrent creator.
                            return Err(DownloadError::Conflict);
                        }
                        Err(_) => return Err(DownloadError::File),
                    }
                }
                Err(_) => return Err(DownloadError::File),
            }
        }
        Err(DownloadError::Conflict)
    }
}
/// Original standalone LRC options (UTF-8 BOM or GBK). Save only adjacent to
/// a completed, ordinary audio file. Never truncate an unrelated sidecar.
pub fn write_lyric_sidecar(audio:&Path,lrc:&str,gbk:bool,overwrite:bool)->Result<(),DownloadError>{
    use std::io::Write;
    if lrc.is_empty(){return Ok(());}
    if !fs::symlink_metadata(audio).is_ok_and(|m|ordinary(&m)&&m.is_file()) {return Err(DownloadError::File);}
    let folder=audio.parent().ok_or(DownloadError::File)?;
    let (mut stage,mut f)=stage_file(folder)?;
    let bytes=if gbk {
        let (bytes,_,had_errors)=encoding_rs::GBK.encode(lrc);
        if had_errors{return Err(DownloadError::InvalidAudio);}
        bytes.into_owned()
    }else{
        let mut bytes=vec![0xef,0xbb,0xbf];bytes.extend_from_slice(lrc.as_bytes());bytes
    };
    f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(|_|DownloadError::File)?;drop(f);
    ensure_root(&stage.root)?;
    let path=stage.root.join(audio.file_name().ok_or(DownloadError::File)?).with_extension("lrc");
    match fs::symlink_metadata(&path) {
        Ok(meta) if overwrite&&ordinary(&meta)&&meta.is_file()=>fs::rename(&stage.path,&path).map_err(|_|DownloadError::Conflict)?,
        Ok(_)=>return Err(DownloadError::Conflict),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>move_new(&stage.path,&path).map_err(|_|DownloadError::File)?,
        Err(_)=>return Err(DownloadError::File)
    }
    stage.published=true;Ok(())
}
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    // No REPLACE_EXISTING flag: race-safe no-clobber on Windows, including
    // filesystems without hard links. WRITE_THROUGH for the final move.
    #[link(name = "kernel32")]
    unsafe extern "system" { fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32; }
    let a = from.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let b = to.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 8) } != 0 { Ok(()) }
    else { Err(io::Error::last_os_error()) }
}
#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    // The final hard link is complete; failure to unlink the private partial
    // is a cleanup issue, not an incomplete or failed user download.
    let _ = fs::remove_file(from);
    Ok(())
}

/// In-memory resumable partial. Never contains a URL, account or credentials.
/// Retain only when the server supplied a strong entity validator. Retry
/// re-resolves and reauthorizes the media, then verifies the HTTP range.
struct ResumeDraft { stage: Stage, received: u64, total: Option<u64>, validator: String, access:MediaAccess, resource:[u8;32] }
/// Durable paused-transfer checkpoint, local profile only. The host must
/// compare its independently captured stable catalog/grant identity before
/// restoring it. It contains no stream URL, cookies, source script or token.
#[derive(Clone,serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeSnapshot {
    root:PathBuf,
    file_name:String,
    received:u64,
    total:Option<u64>,
    validator:String,
    resource:[u8;32],
    checksum:[u8;32],
}
impl std::fmt::Debug for ResumeSnapshot{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        f.debug_struct("ResumeSnapshot").field("received",&self.received).field("total",&self.total).finish_non_exhaustive()
    }
}
fn checkpoint_name(name:&str)->bool{
    name.strip_prefix(".listenfree-").and_then(|n|n.strip_suffix(".part"))
        .is_some_and(|n|n.len()==32&&n.bytes().all(|b|b.is_ascii_hexdigit()))
}
fn valid_validator(v:&str)->bool{
    !v.is_empty()&&v.len()<=1024&&v.bytes().all(|b|(0x20..=0x7e).contains(&b))
        && ((v.starts_with('"')&&v.ends_with('"'))||v.ends_with("GMT"))
}
fn hash_prefix(path:&Path,len:u64)->io::Result<[u8;32]>{
    let file=open_checked(path,false,false)?;
    hash_handle(&file,len)
}
fn hash_handle(file:&File,len:u64)->io::Result<[u8;32]>{
    use sha2::{Sha256,Digest};
    use std::io::{Read,Seek,SeekFrom};
    let mut handle=file;handle.seek(SeekFrom::Start(0))?;
    let mut file=handle.take(len);
    let mut hasher=Sha256::new();
    let mut remaining=len;
    let mut buffer=vec![0u8;64*1024];
    while remaining>0{
        let n=file.read(&mut buffer)?;
        if n==0{return Err(io::Error::other("short partial checkpoint"));}
        hasher.update(&buffer[..n]);remaining-=n as u64;
    }
    Ok(hasher.finalize().into())
}
impl ResumeSnapshot{
    pub fn received(&self)->u64{self.received}
    pub fn total(&self)->Option<u64>{self.total}
    fn path(&self)->Option<PathBuf>{
        if !self.root.is_absolute()||!checkpoint_name(&self.file_name)||self.received==0||self.received>MAX_AUDIO_BYTES
            ||self.total.is_some_and(|n|n<=self.received||n>MAX_AUDIO_BYTES)||!valid_validator(&self.validator){return None;}
        ensure_root(&self.root).ok()?;
        Some(self.root.join(&self.file_name))
    }
    fn verified_path(&self)->Option<PathBuf>{
        let path=self.path()?;
        let meta=fs::symlink_metadata(&path).ok()?;
        if !meta.is_file()||!ordinary(&meta)||meta.len()<self.received||meta.len()>MAX_AUDIO_BYTES{return None;}
        (hash_prefix(&path,self.received).ok().as_ref()==Some(&self.checksum)).then_some(path)
    }
    /// Remove only an actual checkpoint file with the exact safe name and
    /// verified bytes. A changed, redirected or unrelated file is retained.
    pub fn discard(&self)->bool{
        self.verified_path().is_some_and(|path|fs::remove_file(path).is_ok())
    }
}
#[derive(Clone, Default)]
pub struct ResumeSlot(Arc<Mutex<Option<ResumeDraft>>>);
impl ResumeSlot {
    pub fn clear(&self) {
        if let Some(mut d)=self.0.lock().unwrap_or_else(|p|p.into_inner()).take(){d.stage.retained=false;}
    }
    pub fn received(&self)->u64 { self.0.lock().unwrap_or_else(|p|p.into_inner()).as_ref().map_or(0,|d|d.received) }
    fn take(&self)->Option<ResumeDraft>{
        let mut draft=self.0.lock().unwrap_or_else(|p|p.into_inner()).take()?;
        draft.stage.retained=false;Some(draft)
    }
    fn put(&self,draft:ResumeDraft){*self.0.lock().unwrap_or_else(|p|p.into_inner())=Some(draft);}
    /// Snapshot on a blocking worker after a pause/failure, never on GPUI's
    /// render thread. Retain only verified stage bytes with a current grant.
    pub fn snapshot(&self)->Option<ResumeSnapshot>{
        let mut lock=self.0.lock().unwrap_or_else(|p|p.into_inner());
        let d=lock.as_mut()?;
        if !d.access.is_authorized()||!valid_validator(&d.validator){return None;}
        let name=d.stage.path.file_name()?.to_str()?.to_owned();
        if !checkpoint_name(&name)||!fs::symlink_metadata(&d.stage.path).is_ok_and(|m|ordinary(&m)&&m.is_file()&&m.len()==d.received){return None;}
        let checksum=hash_prefix(&d.stage.path,d.received).ok()?;
        d.stage.retained=true;
        Some(ResumeSnapshot{root:d.stage.root.clone(),file_name:name,received:d.received,total:d.total,validator:d.validator.clone(),resource:d.resource,checksum})
    }
    /// Restore only after the UI has recaptured the authorization for the
    /// same stable track and quality. Verify the complete saved prefix; any
    /// extra uncheckpointed bytes are discarded before the HTTP range request.
    pub fn restore(&self,snapshot:&ResumeSnapshot,folder:&Path,access:&MediaAccess)->bool{
        if !access.can_resolve_queue_marker()||self.received()>0||folder.canonicalize().ok().as_ref()!=Some(&snapshot.root){return false;}
        let Some(path)=snapshot.path()else{return false;};
        let Ok(file)=open_checked(&path,true,false)else{return false;};
        if !file.metadata().is_ok_and(|m|m.len()>=snapshot.received&&m.len()<=MAX_AUDIO_BYTES)
            || hash_handle(&file,snapshot.received).ok().as_ref()!=Some(&snapshot.checksum){return false;}
        if file.set_len(snapshot.received).and_then(|_|file.sync_all()).is_err(){return false;}
        self.put(ResumeDraft{stage:Stage{path,root:snapshot.root.clone(),published:false,retained:true},
            received:snapshot.received,total:snapshot.total,validator:snapshot.validator.clone(),access:access.clone(),resource:snapshot.resource});
        true
    }
}
fn validator(response:&zed_reqwest::Response)->Option<String>{
    use zed_reqwest::header::{ETAG,LAST_MODIFIED};
    let etag=response.headers().get(ETAG).and_then(|v|v.to_str().ok());
    etag.filter(|s|s.starts_with('"')&&valid_validator(s))
        .or_else(|| response.headers().get(LAST_MODIFIED).and_then(|v|v.to_str().ok()).filter(|s|valid_validator(s)&&s.len()<=128))
        .map(str::to_owned)
}
fn content_range(response:&zed_reqwest::Response, offset:u64)->Option<u64>{
    let raw=response.headers().get(zed_reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (range,total)=raw.strip_prefix("bytes ")?.split_once('/')?;
    let (begin,end)=range.split_once('-')?;
    let (begin,end,total)=(begin.parse::<u64>().ok()?,end.parse::<u64>().ok()?,total.parse::<u64>().ok()?);
    if begin!=offset || end.checked_add(1)?!=total || total<=offset || total>MAX_AUDIO_BYTES {return None;}
    if response.content_length().is_some_and(|n|n!=total-offset){return None;}
    Some(total)
}
async fn await_authorized<F:std::future::Future>(
    future:F, access:&MediaAccess,cancel:&mut watch::Receiver<bool>,
)->Result<F::Output,DownloadError>{
    let mut future=std::pin::pin!(future);
    loop {
        active(access,cancel)?;
        tokio::select! {
            biased;
            _=wait_cancel(cancel)=>return Err(DownloadError::Cancelled),
            result=&mut future=>{active(access,cancel)?;return Ok(result);}
            _=tokio::time::sleep(PROGRESS_INTERVAL)=>{}
        }
    }
}
/// Fetch authorized audio, retaining a validated partial across a pause or
/// recoverable network interruption in the same application session.
pub async fn fetch_resumable(
    url: PathBuf, access: MediaAccess, folder: PathBuf,
    mut cancel: watch::Receiver<bool>, progress: impl Fn(DownloadProgress),
    resume:&ResumeSlot,
) -> Result<PreparedDownload, DownloadError> {
    active(&access, &cancel)?;
    if !access.validate_path(&url) { return Err(DownloadError::Denied); }
    let url = Url::parse(url.to_str().ok_or(DownloadError::Denied)?).map_err(|_| DownloadError::Denied)?;
    use sha2::{Digest,Sha256};
    // The same catalog task may obtain a refreshed query signature. Range
    // continuation is allowed only at the same origin/path and grant.
    let resource:[u8;32]=Sha256::digest(format!("{}{}",url.origin().ascii_serialization(),url.path()).as_bytes()).into();
    let mut prior=resume.take().filter(|d| d.access==access && d.resource==resource &&
        folder.canonicalize().ok().as_ref()==Some(&d.stage.root)
        && ensure_root(&d.stage.root).is_ok()
        && fs::symlink_metadata(&d.stage.path).is_ok_and(|m|m.is_file()&&ordinary(&m)&&m.len()==d.received)
        && d.received>0 && d.total.is_none_or(|t|d.received<t));
    let request=access.get_download_response(&url,prior.as_ref().map(|d|(d.received,d.validator.as_str())));
    let response=match await_authorized(tokio::time::timeout(STREAM_IO_TIMEOUT,request),&access,&mut cancel).await {
        Ok(Ok(Ok(response)))=>response,
        _=>{
            if let Some(d)=prior.take().filter(|_|access.is_authorized()){resume.put(d);}
            return Err(if *cancel.borrow(){DownloadError::Cancelled}else if !access.is_authorized(){DownloadError::Denied}else{DownloadError::Network});
        }
    };
    active(&access,&cancel)?;
    let status=response.status();
    if response.headers().get(zed_reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
        .is_some_and(|mime| { let mime=mime.to_ascii_lowercase(); mime.starts_with("text/")||mime.contains("json")||mime.contains("xml") })
    {return Err(DownloadError::InvalidAudio);}
    let entity=validator(&response);
    let (stage,file,mut received,total)=if status==zed_reqwest::StatusCode::PARTIAL_CONTENT {
        let d=prior.take().ok_or(DownloadError::Network)?;
        let total=content_range(&response,d.received).ok_or(DownloadError::Network)?;
        if entity.as_ref()!=Some(&d.validator)||d.total.is_some_and(|t|t!=total){return Err(DownloadError::Network);}
        let file=open_checked(&d.stage.path,true,true).map_err(|_|DownloadError::File)?;
        if !file.metadata().is_ok_and(|m|m.len()==d.received){return Err(DownloadError::File);}
        (d.stage,file,d.received,Some(total))
    } else if status==zed_reqwest::StatusCode::OK {
        // Server ignored Range or entity changed: discard old bytes and restart
        // rather than concatenate different encodings or versions.
        drop(prior.take());
        let total=response.content_length();
        if total.is_some_and(|n|n==0||n>MAX_AUDIO_BYTES){return Err(DownloadError::Size);}
        let (stage,file)=stage_file(&folder)?;
        (stage,file,0,total)
    } else {return Err(DownloadError::Network);};
    let mut file=tokio::io::BufWriter::with_capacity(64*1024,tokio::fs::File::from_std(file));
    let mut response=response;
    let mut last=std::time::Instant::now();
    progress(DownloadProgress{received,total});
    let result=async {
        loop {
            active(&access,&cancel)?;
            let chunk=await_authorized(tokio::time::timeout(STREAM_IO_TIMEOUT,response.chunk()),&access,&mut cancel).await?
                .map_err(|_|DownloadError::Network)?.map_err(|_|DownloadError::Network)?;
            let Some(chunk)=chunk else{break;};
            let next=received.checked_add(chunk.len() as u64).ok_or(DownloadError::Size)?;
            if next>MAX_AUDIO_BYTES||total.is_some_and(|n|next>n){return Err(DownloadError::Size);}
            file.write_all(&chunk).await.map_err(|_|DownloadError::File)?;
            received=next;
            if last.elapsed()>=PROGRESS_INTERVAL{progress(DownloadProgress{received,total});last=std::time::Instant::now();}
        }
        if received==0||total.is_some_and(|n|n!=received){return Err(DownloadError::Network);}
        Ok(())
    }.await;
    // Only bytes which really reached disk are eligible for range resume.
    let synced=file.flush().await.is_ok()&&file.get_ref().sync_all().await.is_ok();
    drop(file);
    if !synced{return Err(DownloadError::File);}
    if let Err(error)=result {
        if matches!(error,DownloadError::Cancelled|DownloadError::Network) && access.is_authorized() && received>0
            && total.is_none_or(|n|received<n) && let Some(validator)=entity
            && fs::metadata(&stage.path).is_ok_and(|m|m.len()==received) {
            resume.put(ResumeDraft{stage,received,total,validator,access:access.clone(),resource});
        }
        return Err(error);
    }
    active(&access,&cancel)?;
    let format=AudioFormat::probe(&stage.path)?;
    progress(DownloadProgress{received,total:Some(received)});
    Ok(PreparedDownload{stage,access,format,received})
}
pub async fn fetch(url:PathBuf, access:MediaAccess,folder:PathBuf,cancel:watch::Receiver<bool>,
    progress:impl Fn(DownloadProgress))->Result<PreparedDownload,DownloadError>{
    fetch_resumable(url,access,folder,cancel,progress,&ResumeSlot::default()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staging_is_exclusive_and_removes_only_own_files() {
        let dir = meliora_test_support::TestDir::new("authorized-download-stage");
        let folder = dir.join("downloads");
        let (a, fa) = stage_file(&folder).unwrap();
        let (b, fb) = stage_file(&folder).unwrap();
        assert_ne!(a.path, b.path);
        let ap = a.path.clone(); let bp = b.path.clone();
        drop(fa); drop(a);
        assert!(!ap.exists() && bp.exists());
        drop(fb); drop(b);
        assert!(!bp.exists());
    }
    #[cfg(unix)]
    #[test]
    fn symlink_staging_path_never_opens_for_writing(){
        let dir=meliora_test_support::TestDir::new("download-symlink");
        let original=dir.join("original.wav");fs::write(&original,b"original").unwrap();
        let linked=dir.join(".listenfree-0123456789abcdef0123456789abcdef.part");
        std::os::unix::fs::symlink(&original,&linked).unwrap();
        assert!(open_checked(&linked,true,false).is_err());
        assert_eq!(fs::read(original).unwrap(),b"original");
    }
    #[tokio::test]
    async fn denies_legacy_and_unapproved_before_creating_folder() {
        let dir = meliora_test_support::TestDir::new("authorized-download-deny");
        let folder = dir.join("never-created");
        let (_tx, rx) = watch::channel(false);
        for access in [MediaAccess::Legacy, MediaAccess::Denied] {
            assert!(matches!(fetch("https://example.invalid/a.mp3".into(), access, folder.clone(), rx.clone(), |_|{}).await, Err(DownloadError::Denied)));
            assert!(!folder.exists());
        }
    }
    #[cfg(feature = "listenfree_source_smoke")]
    fn synthetic_wav() -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        let samples = 800u32; let data_len = samples * 2;
        bytes.extend((36 + data_len).to_le_bytes());
        bytes.extend(b"WAVEfmt "); bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); bytes.extend(1u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes()); bytes.extend(16000u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes()); bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data"); bytes.extend(data_len.to_le_bytes());
        for i in 0..samples { bytes.extend((if i%16<8 { 100i16 } else { -100i16 }).to_le_bytes()); }
        bytes
    }
    #[cfg(feature = "listenfree_source_smoke")]
    async fn fixture(status: &str, mime: &str, body: Vec<u8>, declared: usize, folder: PathBuf,
        cancel: watch::Receiver<bool>) -> Result<PreparedDownload, DownloadError> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin=format!("http://{}",server.local_addr().unwrap());
        let header=format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n");
        let worker=tokio::spawn(async move {
            let (mut conn,_)=server.accept().await.unwrap();
            let mut req=Vec::new(); let mut byte=[0];
            while !req.ends_with(b"\r\n\r\n") { conn.read_exact(&mut byte).await.unwrap(); req.push(byte[0]); }
            conn.write_all(header.as_bytes()).await.unwrap();
            let _=conn.write_all(&body).await;
        });
        let result=fetch(format!("{origin}/fresh.flac").into(),MediaAccess::Fixture{origin},folder,cancel, |_|{}).await;
        worker.await.unwrap();
        result
    }
    #[cfg(feature = "listenfree_source_smoke")]
    #[tokio::test]
    async fn loopback_validates_audio_no_clobber_and_cancellation() {
        let dir=meliora_test_support::TestDir::new("authorized-download-real-http");
        let folder=dir.join("downloads");
        let (tx,rx)=watch::channel(false);
        let bytes=synthetic_wav();
        let prepared=fixture("200 OK","audio/wav",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
        assert_eq!(prepared.format(),AudioFormat::Wav);
        let path=folder.canonicalize().unwrap().join("demo.wav");
        assert_eq!(prepared.commit("demo",ExistingPolicy::Skip,&rx).unwrap(),DownloadResult::Saved(path.clone()));
        assert_eq!(fs::read(&path).unwrap(),bytes);
        let prepared=fixture("200 OK","audio/wav",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
        assert_eq!(prepared.commit("demo",ExistingPolicy::Skip,&rx).unwrap(),DownloadResult::Skipped(path.clone()));
        let prepared=fixture("200 OK","audio/wav",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
        assert_eq!(prepared.commit("demo",ExistingPolicy::AutoRename,&rx).unwrap(),DownloadResult::Saved(folder.canonicalize().unwrap().join("demo (2).wav")));
        let prepared=fixture("200 OK","audio/wav",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
        tx.send(true).unwrap();
        assert_eq!(prepared.commit("demo",ExistingPolicy::Overwrite,&rx),Err(DownloadError::Cancelled));
        assert_eq!(fs::read(&path).unwrap(),bytes);
        assert_eq!(fs::read_dir(&folder).unwrap().count(),2);
    }
    #[cfg(feature = "listenfree_source_smoke")]
    #[tokio::test]
    async fn mp3_and_flac_tags_are_written_and_verified_before_publish() {
        use lofty::{file::TaggedFileExt,prelude::ItemKey};
        let dir=meliora_test_support::TestDir::new("authorized-download-tag-roundtrip");
        let folder=dir.join("downloads"); let (_tx,rx)=watch::channel(false);
        let cover=meliora_test_support::audio_fixtures::cover_jpeg();
        for (filename,format) in [("fixture.flac",AudioFormat::Flac),("fixture.mp3",AudioFormat::Mp3)]{
            let bytes=meliora_test_support::audio_fixtures::fixture(filename).to_vec();
            let mut media=fixture("200 OK","application/octet-stream",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
            assert_eq!(media.format(),format);
            media.try_embed("Synthetic",Some("Fixture"),Some("Test"),Some("[00:00.00]Synthetic line"),Some(&cover),&rx).unwrap();
            let DownloadResult::Saved(path)=media.commit("roundtrip",ExistingPolicy::Skip,&rx).unwrap() else{panic!()};
            let tagged=lofty::read_from_path(path).unwrap();
            let tag=tagged.primary_tag().unwrap();
            assert_eq!(tag.get_string(ItemKey::TrackTitle),Some("Synthetic"));
            assert_eq!(tag.get_string(ItemKey::TrackArtist),Some("Fixture"));
            assert_eq!(tag.get_string(ItemKey::AlbumTitle),Some("Test"));
            assert_eq!(tag.get_string(ItemKey::UnsyncLyrics),Some("[00:00.00]Synthetic line"));
            assert_eq!(tag.pictures().len(),1);
        }
    }
    #[cfg(feature = "listenfree_source_smoke")]
    #[tokio::test]
    async fn synthetic_metadata_and_sidecar_keep_audio_and_existing_files() {
        let dir=meliora_test_support::TestDir::new("authorized-download-tags");
        let folder=dir.join("downloads");
        let (_tx,rx)=watch::channel(false);
        let bytes=synthetic_wav();
        let mut prepared=fixture("200 OK","audio/wav",bytes.clone(),bytes.len(),folder.clone(),rx.clone()).await.unwrap();
        let _=prepared.try_embed("Synthetic",Some("Fixture"),Some("Test"),Some("[00:00.00]Synthetic line"),None,&rx);
        // Some containers lack supported tags. A failed optional write never
        // destroys the staged playable audio.
        assert_eq!(AudioFormat::probe(prepared.stage_path()).unwrap(),AudioFormat::Wav);
        let DownloadResult::Saved(audio)=prepared.commit("tags",ExistingPolicy::Skip,&rx).unwrap() else{panic!()};
        write_lyric_sidecar(&audio,"[00:00.00]合成测试",false,false).unwrap();
        let lyric=audio.with_extension("lrc");
        let first=fs::read(&lyric).unwrap();
        assert!(first.starts_with(&[0xef,0xbb,0xbf]));
        assert_eq!(write_lyric_sidecar(&audio,"other",true,false),Err(DownloadError::Conflict));
        assert_eq!(fs::read(&lyric).unwrap(),first);
        write_lyric_sidecar(&audio,"[00:00.00]合成测试",true,true).unwrap();
        assert_eq!(encoding_rs::GBK.decode(&fs::read(lyric).unwrap()).0,"[00:00.00]合成测试");
    }
    #[cfg(feature = "listenfree_source_smoke")]
    #[tokio::test]
    async fn loopback_retries_same_entity_with_verified_http_range() {
        use tokio::io::{AsyncReadExt,AsyncWriteExt};
        let dir=meliora_test_support::TestDir::new("authorized-download-resume");
        let folder=dir.join("downloads");
        let bytes=synthetic_wav(); let size=bytes.len(); let cut=600;
        let server=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin=format!("http://{}",server.local_addr().unwrap());
        let body=bytes.clone();
        let worker=tokio::spawn(async move {
            for attempt in 0..2{
                let (mut conn,_)=server.accept().await.unwrap();
                let mut req=Vec::new(); let mut b=[0];
                while !req.ends_with(b"\r\n\r\n"){conn.read_exact(&mut b).await.unwrap();req.push(b[0]);}
                let req=String::from_utf8(req).unwrap().to_ascii_lowercase();
                if attempt==0 {
                    conn.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {size}\r\nETag: \"exact-synthetic\"\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
                    conn.write_all(&body[..cut]).await.unwrap();
                } else {
                    assert!(req.contains(&format!("range: bytes={cut}-")));
                    assert!(req.contains("if-range: \"exact-synthetic\""));
                    conn.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nContent-Range: bytes {cut}-{}/{size}\r\nETag: \"exact-synthetic\"\r\nConnection: close\r\n\r\n",size-cut,size-1).as_bytes()).await.unwrap();
                    conn.write_all(&body[cut..]).await.unwrap();
                }
            }
        });
        let (_tx,rx)=watch::channel(false);
        let slot=ResumeSlot::default();
        let access=MediaAccess::Fixture{origin:origin.clone()};
        let url=PathBuf::from(format!("{origin}/fresh.flac"));
        assert!(matches!(fetch_resumable(url.clone(),access.clone(),folder.clone(),rx.clone(),|_|{},&slot).await,Err(DownloadError::Network)));
        assert_eq!(slot.received(),cut as u64);
        let snapshot=slot.snapshot().expect("durable checkpoint");
        let encoded=serde_json::to_string(&snapshot).unwrap();
        assert!(!encoded.contains("http://")&&!encoded.contains("https://"));
        drop(slot); // process/session owner gone; checkpoint remains
        let recovered:ResumeSnapshot=serde_json::from_str(&encoded).unwrap();
        let partial=recovered.path().unwrap();
        let mut changed=fs::read(&partial).unwrap();changed[0]^=0x20;
        fs::write(&partial,&changed).unwrap();
        let slot=ResumeSlot::default();
        assert!(!slot.restore(&recovered,&folder,&access));
        assert!(!recovered.discard());assert_eq!(fs::read(&partial).unwrap(),changed);
        fs::write(&partial,&bytes[..cut]).unwrap();
        assert!(slot.restore(&recovered,&folder,&access));
        let stage=fetch_resumable(url,access,folder.clone(),rx.clone(),|_|{},&slot).await.unwrap();
        assert_eq!(slot.received(),0);
        let DownloadResult::Saved(path)=stage.commit("retry",ExistingPolicy::Skip,&rx).unwrap() else{panic!("not saved")};
        assert_eq!(fs::read(path).unwrap(),bytes);
        assert_eq!(fs::read_dir(folder).unwrap().count(),1);
        worker.await.unwrap();
    }
    #[cfg(feature = "listenfree_source_smoke")]
    #[tokio::test]
    async fn loopback_rejects_short_and_non_audio_bodies_without_partial_files() {
        let dir=meliora_test_support::TestDir::new("authorized-download-reject");
        let folder=dir.join("downloads");
        let (_tx,rx)=watch::channel(false);
        assert!(matches!(fixture("200 OK","application/json",b"{}".to_vec(),2,folder.clone(),rx.clone()).await,Err(DownloadError::InvalidAudio)));
        assert!(!folder.exists());
        assert!(matches!(fixture("200 OK","audio/wav",b"not audio".to_vec(),9,folder.clone(),rx.clone()).await,Err(DownloadError::InvalidAudio)));
        assert_eq!(fs::read_dir(&folder).unwrap().count(),0);
        assert!(matches!(fixture("200 OK","audio/wav",synthetic_wav(),90000,folder.clone(),rx).await,Err(DownloadError::Network)));
        assert_eq!(fs::read_dir(&folder).unwrap().count(),0);
    }
}
