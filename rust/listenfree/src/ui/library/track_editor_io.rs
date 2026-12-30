//! Local tag editor I/O, performed only after an explicit local-track selection.
//! Never write through a symlink or network URI. Stage and verify the same-directory
//! copy before replacing the source; failed tag encoding leaves the source intact.
use super::track_editor::model::{
    EditorArtworkRef, EditorDraft, EditorField, TrackEditorData, TrackEditorFields,
    TrackFileProperties, format_duration_ms,
};
use anyhow::{Context as _, Result, ensure};
use lofty::{
    config::WriteOptions,
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    prelude::ItemKey,
    tag::{Tag, TagExt, TagType},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const FIELDS: [EditorField; 11] = [
    EditorField::Title, EditorField::Artist, EditorField::Album, EditorField::Genre,
    EditorField::Year, EditorField::Track, EditorField::Disc, EditorField::AlbumArtist,
    EditorField::Composer, EditorField::Comment, EditorField::Lyrics,
];

fn key(field: EditorField, tag_type: TagType) -> ItemKey {
    match field {
        EditorField::Title => ItemKey::TrackTitle,
        EditorField::Artist => ItemKey::TrackArtist,
        EditorField::Album => ItemKey::AlbumTitle,
        EditorField::Genre => ItemKey::Genre,
        EditorField::Year => ItemKey::RecordingDate,
        EditorField::Track => ItemKey::TrackNumber,
        EditorField::Disc => ItemKey::DiscNumber,
        EditorField::AlbumArtist => ItemKey::AlbumArtist,
        EditorField::Composer => ItemKey::Composer,
        EditorField::Comment => ItemKey::Comment,
        EditorField::Lyrics => if tag_type == TagType::Id3v2 { ItemKey::UnsyncLyrics } else { ItemKey::Lyrics },
    }
}

fn item_keys(field: EditorField, tag_type: TagType) -> Vec<ItemKey> {
    match field {
        EditorField::Year => vec![key(field, tag_type), ItemKey::Year],
        EditorField::Lyrics => vec![key(field, tag_type), if tag_type == TagType::Id3v2 { ItemKey::Lyrics } else { ItemKey::UnsyncLyrics }],
        EditorField::Comment if tag_type == TagType::VorbisComments => vec![ItemKey::Comment, ItemKey::Description],
        _ => vec![key(field, tag_type)],
    }
}

fn values(tag: &Tag, field: EditorField) -> String {
    for k in item_keys(field, tag.tag_type()) {
        let out = tag.get_strings(k).collect::<Vec<_>>().join(" / ");
        if !out.is_empty() { return out; }
    }
    // FFmpeg and other writers may represent an MP3 comment as a TXXX
    // user text frame. Lofty preserves that frame in its companion tag.
    if field == EditorField::Comment && tag.tag_type() == TagType::Id3v2 {
        let id3 = lofty::id3::v2::Id3v2Tag::from(tag.clone());
        for name in ["comment", "COMMENT", "Comment"] {
            if let Some(value) = id3.get_user_text(name) {
                return value.to_owned();
            }
        }
    }
    String::new()
}

fn fields(tagged: &TaggedFile) -> TrackEditorFields {
    let mut fields = TrackEditorFields::default();
    let first = tagged.primary_tag();
    for field in FIELDS {
        let mut value = first.map(|t| values(t, field)).unwrap_or_default();
        if value.is_empty() {
            for tag in tagged.tags() {
                value = values(tag, field);
                if !value.is_empty() { break; }
            }
        }
        fields.set(field, value);
    }
    fields
}

fn local_regular(path: &Path) -> Result<Metadata> {
    let string = path.to_str().context("路径不是 UTF-8")?;
    ensure!(EditorArtworkRef::EmbeddedTrack(string.to_owned()).is_local_only(), "仅支持绝对本地文件路径");
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file() && !meta.file_type().is_symlink(), "不是普通本地文件");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "不编辑重解析点");
    }
    // Resolve the full path; a local drive symlink/junction to a UNC path
    // is not a locally authorized file. Reject indirect paths before saving.
    let canonical = fs::canonicalize(path)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        ensure!(matches!(canonical.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))), "目标不是本地磁盘");
    }
    #[cfg(not(windows))]
    ensure!(canonical.is_absolute(), "目标不是绝对路径");
    Ok(meta)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Stamp {
    canonical: PathBuf,
    len: u64,
    modified: SystemTime,
    digest: [u8;32],
    #[cfg(unix)]
    inode: (u64,u64),
    #[cfg(windows)]
    identity: (u32, u64, u32),
}

#[cfg(windows)]
fn file_identity(file: &File) -> Result<(u32, u64, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION
    }};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
    Ok((info.dwVolumeSerialNumber,
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        info.nNumberOfLinks))
}

fn stamp(path: &Path) -> Result<Stamp> {
    let before = local_regular(path)?;
    let canonical = fs::canonicalize(path)?;
    let mut f = File::open(path)?;
    #[cfg(windows)]
    let identity = file_identity(&f)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buffer)?;
        if n == 0 { break; }
        hasher.update(&buffer[..n]);
    }
    let after = local_regular(path)?;
    ensure!(before.len() == after.len() && before.modified()? == after.modified()? && canonical == fs::canonicalize(path)?, "文件读取期间发生变化");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!((before.dev(),before.ino()) == (after.dev(),after.ino()) && (before.dev(),before.ino()) == (f.metadata()?.dev(),f.metadata()?.ino()), "文件身份发生变化");
    }
    #[cfg(windows)]
    ensure!(file_identity(&File::open(path)?)? == identity, "文件身份发生变化");
    Ok(Stamp {
        canonical, len: after.len(), modified: after.modified()?, digest: hasher.finalize().into(),
        #[cfg(unix)]
        inode: { use std::os::unix::fs::MetadataExt; (after.dev(),after.ino()) },
        #[cfg(windows)]
        identity,
    })
}

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(crate) struct PendingProtection {
    source:Stamp,
    sidecar:Option<Stamp>,
}
impl Stamp {
    fn fast_matches(&self,path:&Path)->Result<bool>{
        let meta=local_regular(path)?;
        if self.canonical!=fs::canonicalize(path)? || self.len!=meta.len() || self.modified!=meta.modified()? {return Ok(false);}
        #[cfg(unix)] {
            use std::os::unix::fs::MetadataExt;
            if self.inode!=(meta.dev(),meta.ino()){return Ok(false);}
        }
        #[cfg(windows)] {if self.identity!=file_identity(&File::open(path)?)?{return Ok(false);}}
        Ok(true)
    }
}
impl PendingProtection {
    pub(crate) fn fast_matches(&self,path:&Path)->Result<bool>{
        if !self.source.fast_matches(path)? {return Ok(false);}
        let lrc=path.with_extension("lrc");
        match &self.sidecar {
            Some(s)=>s.fast_matches(&lrc),
            None=>match fs::symlink_metadata(&lrc){
                Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(true),
                Ok(_)=>Ok(false),
                Err(e)=>Err(e.into()),
            }
        }
    }
}
#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    pub data: TrackEditorData,
    source: Stamp,
    sidecar: Option<Stamp>,
    pub can_save: bool,
    pub duration_ms: u64,
}

impl Snapshot {
    pub(super) fn protection(&self)->PendingProtection {
        PendingProtection{source:self.source.clone(),sidecar:self.sidecar.clone()}
    }
}

fn writable_type(file: FileType) -> bool {
    matches!(
        file,
        FileType::Flac
            | FileType::Mpeg
            | FileType::Mp4
            | FileType::Vorbis
            | FileType::Opus
            | FileType::Wav
            | FileType::WavPack
            | FileType::Ape
    )
}

fn existing_sidecar(path: &Path) -> Result<Option<(Stamp,String)>> {
    let sidecar = path.with_extension("lrc");
    match fs::symlink_metadata(&sidecar) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(_) => {
            let s = stamp(&sidecar)?;
            // Text editor: cap unusually large sidecars before allocating.
            ensure!(s.len <= 8 * 1024 * 1024, "歌词文件超过 8 MiB");
            let content = fs::read_to_string(&sidecar).context("歌词文件不是 UTF-8")?;
            ensure!(stamp(&sidecar)? == s, "歌词在读取时发生变化");
            Ok(Some((s, content)))
        }
    }
}

pub(super) fn read_track(id: i64, path: &Path) -> Result<Snapshot> {
    let source = stamp(path)?;
    let tagged = lofty::read_from_path(path)?;
    let mut fields = fields(&tagged);
    let sidecar = existing_sidecar(path)?;
    if let Some((_, lyrics)) = &sidecar { fields.lyrics = lyrics.clone(); }
    let props = tagged.properties();
    let duration = props.duration().as_millis().min(u64::MAX as u128) as u64;
    let file_format = match tagged.file_type() {
        FileType::Flac => "FLAC".to_owned(),
        FileType::Mpeg => "MP3".to_owned(),
        FileType::Mp4 => "M4A".to_owned(),
        FileType::Vorbis => "OGG".to_owned(),
        FileType::Opus => "OPUS".to_owned(),
        FileType::Wav => "WAV".to_owned(),
        FileType::WavPack => "WV".to_owned(),
        FileType::Ape => "APE".to_owned(),
        other => format!("{other:?}"),
    };
    let path_str = path.to_str().context("路径不是 UTF-8")?.to_owned();
    let artwork = tagged.tags().iter().any(|t| !t.pictures().is_empty())
        .then(|| EditorArtworkRef::EmbeddedTrack(path_str.clone()));
    ensure!(source.fast_matches(path)?, "文件读取期间发生变化");
    let meta = local_regular(path)?;
    let can_save = writable_type(tagged.file_type()) && !meta.permissions().readonly()
        && {
            #[cfg(unix)] { use std::os::unix::fs::MetadataExt; meta.nlink() == 1 }
            #[cfg(windows)] { source.identity.2 == 1 }
            #[cfg(not(any(windows, unix)))] { true }
        };
    let modified = chrono::DateTime::<chrono::Local>::from(source.modified).to_rfc3339();
    Ok(Snapshot {
        data: TrackEditorData {
            id, path: path_str, fields, artwork,
            properties: TrackFileProperties {
                format: Some(file_format), codec: None,
                bitrate: props.audio_bitrate().map(u64::from),
                sample_rate: props.sample_rate(), bit_depth: props.bit_depth().map(u16::from),
                channels: props.channels().map(u16::from), file_size: Some(source.len),
                duration: Some(format_duration_ms(duration)), modified: Some(modified),
            },
        },
        source, sidecar: sidecar.map(|(s,_)| s), can_save, duration_ms: duration,
    })
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}
impl Stage {
    fn open_for(path: &Path) -> Result<(Self, File)> {
        let parent = path.parent().context("无父目录")?;
        let ext = path.extension().and_then(|x|x.to_str()).unwrap_or("tmp");
        for _ in 0..8 {
            let name = format!(".listenfree-edit-{:016x}.{ext}", rand::random::<u64>());
            let staged = parent.join(name);
            match OpenOptions::new().read(true).write(true).create_new(true).open(&staged) {
                Ok(f) => return Ok((Stage(staged), f)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::bail!("无法建立同目录临时文件")
    }
}

fn replacement(original: &Path, stage: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        // ReplaceFile preserves Windows attributes/ACL rather than deleting
        // the original then renaming. A sharing violation is a save failure.
        use std::os::windows::ffi::OsStrExt;
        use windows::{core::PCWSTR, Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS}};
        let original: Vec<u16> = original.as_os_str().encode_wide().chain(Some(0)).collect();
        let stage: Vec<u16> = stage.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe { ReplaceFileW(PCWSTR(original.as_ptr()), PCWSTR(stage.as_ptr()), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) }?;
    }
    #[cfg(not(windows))]
    fs::rename(stage, original)?;
    Ok(())
}

fn writable_keys(tag: &Tag, field: EditorField) -> Vec<ItemKey> {
    if field == EditorField::Comment && tag.tag_type() == TagType::VorbisComments {
        // A distinct DESCRIPTION can coexist with COMMENT; don't erase it.
        if tag.get_strings(ItemKey::Comment).next().is_none() && tag.get_strings(ItemKey::Description).next().is_some() {
            return vec![ItemKey::Description];
        }
        return vec![ItemKey::Comment];
    }
    item_keys(field, tag.tag_type())
}

fn dirty(draft:&EditorDraft,field:EditorField,force_lyrics:bool)->bool {
    draft.is_field_dirty(field)||(force_lyrics&&field==EditorField::Lyrics)
}
fn write_changes(tag: &mut Tag, draft: &EditorDraft,force_lyrics:bool) -> Result<()> {
    for field in FIELDS {
        if !dirty(draft,field,force_lyrics) { continue; }
        let keys = writable_keys(tag, field);
        let k = keys[0];
        for alias in keys { tag.remove_key(alias); }
        let raw = draft.field(field);
        let value = if field == EditorField::Lyrics { raw } else { raw.trim() };
        if !value.is_empty() {
            ensure!(tag.insert_text(k, value.to_owned()), "此格式不支持写入 {:?}", field);
        }
    }
    Ok(())
}

/// Returns whether a file actually changed. Only the captured draft is saved.
/// An existing LRC is updated after the audio file; if that second replacement
/// fails, the caller reports the partial result honestly and requires reopen.
pub(super) fn save_track(snapshot: &Snapshot, draft: &EditorDraft) -> Result<bool> {
    save_track_with_artwork(snapshot,draft,None)
}
pub(super) fn save_track_with_artwork(snapshot: &Snapshot, draft: &EditorDraft, artwork: Option<&super::metadata_artwork::StagedArtwork>) -> Result<bool> {
    save_with_options(snapshot,draft,artwork,false)
}
pub(super) fn save_matched_lyrics(snapshot:&Snapshot,raw:String)->Result<bool> {
    let mut draft=EditorDraft::from_data(&snapshot.data);
    draft.set_field(EditorField::Lyrics,raw);
    save_with_options(snapshot,&draft,None,true)
}
fn read_lyric_tags(path: &Path) -> Result<TaggedFile> {
    local_regular(path)?;
    let options = lofty::config::ParseOptions::new().read_cover_art(false).read_properties(false);
    Ok(lofty::probe::Probe::open(path)?.options(options).read()?)
}

pub(crate) fn embedded_lyrics(path: &Path) -> Result<String> {
    Ok(fields(&read_lyric_tags(path)?).lyrics)
}

/// As in PortableSession::loadLyrics, select one complete document. The
/// editor's display separator would splice the next USLT into the last row.
pub(crate) fn playback_embedded_lyrics(path: &Path) -> Option<String> {
    let tagged = read_lyric_tags(path).ok()?;
    let primary = tagged.primary_tag_type();
    let other_tags = tagged.tags().iter().filter(|tag| tag.tag_type() != primary);
    for tag in tagged.primary_tag().into_iter().chain(other_tags) {
        for key in item_keys(EditorField::Lyrics, tag.tag_type()) {
            if let Some(text) = tag.get_strings(key).find(|value| {
                value.len() <= meliora_core::media::text::LOCAL_LYRIC_LIMIT
                    && !value.trim_start_matches('\u{feff}').trim().is_empty()
            }) {
                return Some(text.to_owned());
            }
        }
    }
    None
}
pub(super) fn already_matched(path:&Path,raw:&str)->Result<bool>{
    if embedded_lyrics(path)?!=raw{return Ok(false);}
    Ok(existing_sidecar(path)?.is_none_or(|(_,text)|text==raw))
}
pub(super) struct StagedSave {
    path: PathBuf,
    protection: PendingProtection,
    source: Stamp,
    sidecar: Option<Stamp>,
    audio_stage: Stage,
    lyric_stage: Option<(PathBuf, Stage)>,
}

#[derive(Debug)]
pub(super) enum CommitError {
    Busy,
    Other(anyhow::Error),
}

impl CommitError {
    pub(super) fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::Busy => meliora_core::media::local_write_lease::WriteLeaseError::Busy.into(),
            Self::Other(err) => err,
        }
    }
}

/// Phase 1 of local tag editing: validate snapshot & draft, copy the original
/// file read-only to a same-directory temporary file, write Lofty tags/cover,
/// verify full round-trip + audio properties, and stage any sidecar `.lrc`.
///
/// Deliberately does NOT acquire `local_write_lease::try_writer` so the
/// currently playing track can keep playing uninterrupted throughout staging.
pub(super) fn stage_save(
    snapshot: &Snapshot,
    draft: &EditorDraft,
    artwork: Option<&super::metadata_artwork::StagedArtwork>,
    force_lyrics: bool,
) -> Result<Option<StagedSave>> {
    ensure!(snapshot.can_save && draft.matches_identity(snapshot.data.id, &snapshot.data.path), "该文件不可写或编辑身份已失效");
    ensure!(draft.initial_fields == snapshot.data.fields && draft.initial_artwork==snapshot.data.artwork, "封面或草稿身份已失效，请重新打开");
    let replacement_picture=if draft.is_artwork_dirty() {
        let artwork=artwork.context("没有用户已预览并选中的封面")?;
        ensure!(matches!(&draft.artwork_replacement,Some(EditorArtworkRef::ImagePath(path)) if Path::new(path)==artwork.path), "已选封面身份失效");
        Some(artwork.picture()?)
    } else {None};
    if !draft.is_dirty()&&!force_lyrics { return Ok(None); }
    let path = Path::new(&snapshot.data.path);
    ensure!(stamp(path)? == snapshot.source, "文件已被其他程序修改，请重新打开");
    let meta = local_regular(path)?;
    ensure!(!meta.permissions().readonly(), "文件只读");
    #[cfg(windows)]
    ensure!(file_identity(&File::open(path)?)?.2 == 1, "不替换硬链接文件");
    #[cfg(unix)]
    { use std::os::unix::fs::MetadataExt; ensure!(meta.nlink() == 1, "不替换硬链接文件"); }
    let (stage, mut out) = Stage::open_for(path)?;
    io::copy(&mut File::open(path)?, &mut out)?;
    out.sync_all()?;
    drop(out);
    ensure!(stamp(&stage.0)?.digest == snapshot.source.digest, "复制期间文件发生变化");
    let mut tagged = lofty::read_from_path(&stage.0)?;
    ensure!(writable_type(tagged.file_type()), "此音频格式暂不支持安全保存");
    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() { tagged.insert_tag(Tag::new(tag_type)); }
    let original_tags = tagged.tags().to_vec();
    let tag = tagged.primary_tag_mut().context("没有可编辑标签")?;
    write_changes(tag, draft,force_lyrics)?;
    if let Some(picture)=replacement_picture {
        tag.remove_picture_type(lofty::picture::PictureType::CoverFront);
        tag.push_picture(picture);
    }
    let expected_primary_pictures=tag.pictures().to_vec();
    if tag.tag_type() == TagType::Id3v2 {
        let mut id3 = lofty::id3::v2::Id3v2Tag::from(tag.clone());
        if dirty(draft,EditorField::Comment,force_lyrics) {
            for name in ["comment", "COMMENT", "Comment"] { id3.remove_user_text(name); }
        }
        // Locked Lofty 0.25.1 normalizes this TXXX on reads but drops it in
        // the generic Tag → ID3 mapping (see meliora-test-support fixture).
        // Restore the unedited field explicitly; read-back still verifies it.
        let release_id = tag.get_strings(ItemKey::MusicBrainzReleaseId).collect::<Vec<_>>().join("\0");
        if !release_id.is_empty() {
            id3.insert_user_text("MusicBrainz Album Id".to_owned(), release_id);
        }
        let options = WriteOptions::default().use_id3v23(id3.original_version() == lofty::id3::v2::Id3v2Version::V3);
        id3.save_to_path(&stage.0, options)?;
    } else {
        tag.save_to_path(&stage.0, WriteOptions::default())?;
    }
    // Clear edited/cleared fields from secondary tags (e.g. ID3v1 companion on MP3)
    // so clearing a tag in ID3v2 never falls back to stale ID3v1 values on read-back.
    let secondary_types: Vec<TagType> = tagged
        .tags()
        .iter()
        .map(Tag::tag_type)
        .filter(|&t| t != tag_type)
        .collect();
    let mut cleared_secondary_keys: Vec<(TagType, Vec<ItemKey>)> = Vec::new();
    for sec_type in secondary_types {
        let Some(sec) = tagged.tag_mut(sec_type) else {
            continue;
        };
        let mut removed = Vec::new();
        for field in FIELDS {
            if !dirty(draft, field, force_lyrics) {
                continue;
            }
            for alias in writable_keys(sec, field) {
                if sec.get_strings(alias).next().is_some() {
                    sec.remove_key(alias);
                    removed.push(alias);
                }
            }
        }
        if !removed.is_empty() {
            sec.save_to_path(&stage.0, WriteOptions::default())?;
            cleared_secondary_keys.push((sec_type, removed));
        }
    }
    let checked = lofty::read_from_path(&stage.0)?;
    // No destructive fallback: a write that cannot round-trip the requested
    // field or that changes a different displayed field is rejected.
    let got = fields(&checked);
    ensure!(checked.primary_tag().is_some_and(|t|t.pictures()==expected_primary_pictures.as_slice()),"封面写入后核验失败");
    for tag in &original_tags {
        let corresponding = checked.tag(tag.tag_type()).context("保存时丢失原标签块")?;
        let expected_pictures=if tag.tag_type()==tag_type{expected_primary_pictures.as_slice()}else{tag.pictures()};
        ensure!(corresponding.pictures() == expected_pictures, "保存时封面发生变化");
        let dirty: Vec<ItemKey> = if tag.tag_type() == tag_type {
            FIELDS.into_iter().filter(|f| dirty(draft,*f,force_lyrics))
                .flat_map(|f| writable_keys(tag, f)).collect()
        } else {
            cleared_secondary_keys
                .iter()
                .find(|(t, _)| *t == tag.tag_type())
                .map(|(_, keys)| keys.clone())
                .unwrap_or_default()
        };
        let untouched = |t: &Tag| {
            let mut result = std::collections::HashMap::new();
            for item in t.items().filter(|i| !dirty.contains(&i.key())) {
                *result.entry(item.clone()).or_insert(0usize) += 1;
            }
            result
        };
        let before = untouched(tag);
        let after = untouched(corresponding);
        if before != after {
            let changed: Vec<_> = before.keys().chain(after.keys())
                .filter(|item| before.get(*item) != after.get(*item))
                .map(|item| item.key()).collect();
            anyhow::bail!("未编辑的标签发生变化，已取消保存：{:?}", changed);
        }
    }
    for field in FIELDS {
        let expected = if dirty(draft,field,force_lyrics) {
            if field == EditorField::Lyrics { draft.field(field) } else { draft.field(field).trim() }
        } else if field == EditorField::Lyrics && snapshot.sidecar.is_some() {
            continue; // sidecar was displayed instead of the embedded lyric
        } else { draft.initial_fields.get(field) };
        ensure!(got.get(field) == expected, "标签写入后核验失败：{:?}", field);
    }
    ensure!(checked.properties().duration() == tagged.properties().duration()
        && checked.properties().sample_rate() == tagged.properties().sample_rate()
        && checked.properties().channels() == tagged.properties().channels(), "音频属性异常");
    OpenOptions::new().read(true).write(true).open(&stage.0)?.sync_all()?;
    fs::set_permissions(&stage.0, meta.permissions())?;

    let lrc = path.with_extension("lrc");
    let lyric_stage = if dirty(draft,EditorField::Lyrics,force_lyrics) {
        let current = existing_sidecar(path)?.map(|(s,_)|s);
        ensure!(current == snapshot.sidecar, "同名歌词文件已发生变化，请重新打开");
        if snapshot.sidecar.is_some() {
            let (stage, mut file) = Stage::open_for(&lrc)?;
            file.write_all(draft.field(EditorField::Lyrics).as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::set_permissions(&stage.0, local_regular(&lrc)?.permissions())?;
            Some((lrc, stage))
        } else { None }
    } else { None };
    Ok(Some(StagedSave {
        path: path.to_path_buf(),
        protection: snapshot.protection(),
        source: snapshot.source.clone(),
        sidecar: snapshot.sidecar.clone(),
        audio_stage: stage,
        lyric_stage,
    }))
}

/// Phase 2 of local tag editing: acquire the exclusive cross-process write lease,
/// re-verify the source & sidecar have not changed since staging, and atomically
/// replace the target files. Returns `Err(CommitError::Busy)` if a decoder or
/// preloaded stream currently holds a shared read lease, leaving the staged temp
/// files intact for immediate retry after playback coordination releases them.
pub(super) fn commit_staged(staged: &StagedSave) -> std::result::Result<(), CommitError> {
    let _write_lease = match meliora_core::media::local_write_lease::try_writer(&staged.path) {
        Ok(lease) => lease,
        Err(meliora_core::media::local_write_lease::WriteLeaseError::Busy) => {
            return Err(CommitError::Busy);
        }
        Err(err) => return Err(CommitError::Other(err.into())),
    };
    let fast_ok = staged
        .protection
        .fast_matches(&staged.path)
        .map_err(CommitError::Other)?;
    if !fast_ok || stamp(&staged.path).map_err(CommitError::Other)? != staged.source {
        return Err(CommitError::Other(anyhow::anyhow!(
            "文件或歌词在保存期间发生变化，请重新打开"
        )));
    }
    if staged.lyric_stage.is_some()
        && existing_sidecar(&staged.path)
            .map_err(CommitError::Other)?
            .map(|(s, _)| s)
            != staged.sidecar
    {
        return Err(CommitError::Other(anyhow::anyhow!(
            "歌词文件已发生变化，请重新打开"
        )));
    }
    replacement(&staged.path, &staged.audio_stage.0).map_err(CommitError::Other)?;
    if let Some((lrc, stage)) = &staged.lyric_stage {
        replacement(lrc, &stage.0)
            .context("音频标签已保存，但同名 LRC 更新失败，请重新打开后重试")
            .map_err(CommitError::Other)?;
    }
    Ok(())
}

fn save_with_options(snapshot:&Snapshot,draft:&EditorDraft,artwork:Option<&super::metadata_artwork::StagedArtwork>,force_lyrics:bool)->Result<bool>{
    if !draft.is_dirty()&&!force_lyrics {
        ensure!(snapshot.can_save && draft.matches_identity(snapshot.data.id, &snapshot.data.path), "该文件不可写或编辑身份已失效");
        ensure!(draft.initial_fields == snapshot.data.fields && draft.initial_artwork==snapshot.data.artwork, "封面或草稿身份已失效，请重新打开");
        return Ok(false);
    }
    let path = Path::new(&snapshot.data.path);
    // Uncoordinated background writers avoid staging copies while a decoder is busy.
    drop(meliora_core::media::local_write_lease::try_writer(path)?);
    let Some(staged) = stage_save(snapshot, draft, artwork, force_lyrics)? else {
        return Ok(false);
    };
    commit_staged(&staged).map_err(CommitError::into_anyhow)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_test_support::{TestDir, audio_fixtures::fixture};

    #[test]
    fn staged_tags_round_trip_and_stale_snapshot_is_rejected() {
        let dir = TestDir::new("listenfree-tag-editor");
        for name in ["fixture.flac", "fixture.mp3"] {
            let path = dir.join(name);
            fs::write(&path, fixture(name)).unwrap();
            let sidecar = path.with_extension("lrc");
            fs::write(&sidecar, "[00:00.00]Original lyric").unwrap();
            let snapshot = read_track(17, &path).unwrap();
            assert!(snapshot.can_save);
            assert_eq!(snapshot.data.fields.lyrics, "[00:00.00]Original lyric");
            let original = fs::read(&path).unwrap();
            let mut changed = EditorDraft::from_data(&snapshot.data);
            assert!(!save_track(&snapshot, &changed).unwrap());
            assert_eq!(fs::read(&path).unwrap(), original);
            changed.set_field(EditorField::Title, "Changed title".into());
            changed.set_field(EditorField::Lyrics, "[00:00.00]New lyric".into());
            assert!(save_track(&snapshot, &changed).unwrap());
            assert_eq!(fs::read_to_string(&sidecar).unwrap(), "[00:00.00]New lyric");
            let after = read_track(17, &path).unwrap();
            assert_eq!(after.data.fields.title, "Changed title");
            assert_eq!(after.data.fields.lyrics, "[00:00.00]New lyric");
            assert_eq!(after.data.fields.artist, snapshot.data.fields.artist);
            let saved = fs::read(&path).unwrap();
            assert!(save_track(&snapshot, &changed).is_err());
            assert_eq!(fs::read(&path).unwrap(), saved);
        }
        assert!(fs::read_dir(dir.path()).unwrap().all(|item| !item.unwrap().file_name().to_string_lossy().starts_with(".listenfree-edit-")));
    }

    #[test]
    fn playback_does_not_join_separate_embedded_lyric_documents() {
        use lofty::tag::{ItemValue, TagItem};
        let dir = TestDir::new("local-multiple-lyrics");
        let path = dir.join("multiple.flac");
        fs::write(&path, fixture("fixture.flac")).unwrap();
        let mut audio = lofty::read_from_path(&path).unwrap();
        let tag = audio.primary_tag_mut().unwrap();
        let first = "[00:01.00]<0,300>Sample";
        let second = "[00:01.00]翻译";
        tag.remove_key(ItemKey::Lyrics);
        for text in [first, second] {
            assert!(tag.push(TagItem::new(ItemKey::Lyrics, ItemValue::Text(text.into()))));
        }
        audio.save_to_path(&path, WriteOptions::default()).unwrap();
        assert_eq!(embedded_lyrics(&path).unwrap(), format!("{first} / {second}"));
        assert_eq!(playback_embedded_lyrics(&path).as_deref(), Some(first));
    }

    #[test]
    fn original_awlrc_bundle_saves_to_real_local_tags_and_existing_sidecar() {
        use base64::{Engine,engine::general_purpose::STANDARD};
        let dir=TestDir::new("listenfree-awlrc-tag");
        let plain="[00:01.000]合成演示";
        let words="[00:01.000]<2,100>合成<102,50>演示";
        let translation="[00:01.000]synthetic display";
        let roman="[00:01.000]he cheng";
        let bundle=format!("[awlrc:awlrc:{},lrc:{},tlrc:{},rlrc:{}]\n{}",STANDARD.encode(words),STANDARD.encode(plain),
            STANDARD.encode(translation),STANDARD.encode(roman),plain);
        for name in ["fixture.flac","fixture.mp3"] {
            let path=dir.join(name);fs::write(&path,fixture(name)).unwrap();
            let sidecar=path.with_extension("lrc");fs::write(&sidecar,"[00:01.000]before").unwrap();
            let original=read_track(71,&path).unwrap();
            let mut draft=EditorDraft::from_data(&original.data);
            draft.set_field(EditorField::Lyrics,bundle.clone());
            assert!(save_track(&original,&draft).unwrap());
            assert_eq!(fs::read_to_string(&sidecar).unwrap(),bundle);
            fs::remove_file(&sidecar).unwrap();
            let after=read_track(71,&path).unwrap();
            assert_eq!(after.data.fields.lyrics,bundle);
            assert_eq!(after.data.fields.title,original.data.fields.title);
            assert_eq!(after.data.fields.artist,original.data.fields.artist);
            let parsed=crate::ui::lyrics::parse_lyrics(&after.data.fields.lyrics).unwrap();
            assert_eq!(parsed[0].words[0].time_ms,1002);
            assert_eq!(parsed[0].translation.as_deref(),Some("synthetic display"));
            assert_eq!(parsed[0].romanization.as_deref(),Some("he cheng"));
        }
    }

    #[tokio::test]
    async fn indexed_track_reads_live_embedded_words_even_with_a_missing_or_stale_scan() {
        use crate::ui::lyrics::Lyrics;
        use meliora_library::testing::{create_test_pool, insert_metadata, track_metadata};
        let (dir, pool) = create_test_pool("indexed-embedded-lyrics").await;
        let timed = "[00:01.000]<0,200>Test <200,125>A\n[00:01.000]测试甲";
        for (i, cached) in [None, Some("[00:01.000]old translation"), Some("[1000,500]<0,500,0>old")].into_iter().enumerate() {
            let name = if i == 1 { "fixture.mp3" } else { "fixture.flac" };
            let path = dir.join(&format!("local.{i}.{name}"));
            fs::write(&path, fixture(name)).unwrap();
            let mut meta = track_metadata("Local", "Local", "Local", i as u64 + 1);
            meta.lyrics = cached.map(str::to_owned);
            let mut conn = pool.acquire().await.unwrap();
            insert_metadata(&mut conn, &meta, camino::Utf8Path::from_path(&path).unwrap()).await.unwrap();
            drop(conn);
            let item = meliora_library::db::get_track_by_path(&pool, &path).await.unwrap().unwrap();
            let snapshot = read_track(item.id, &path).unwrap();
            save_matched_lyrics(&snapshot, timed.into()).unwrap();
            fs::write(path.with_extension("krc"), "[1000,500]<0,500,0>old").unwrap();
            let before = fs::read(&path).unwrap();
            let (raw, parsed) = Lyrics::load_lyrics_off_thread(&pool, path.clone()).await;
            assert_eq!(raw.as_deref(), Some(timed));
            let rows = parsed.unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].text.as_str(), "Test A");
            assert_eq!(rows[0].translation.as_deref(), Some("测试甲"));
            assert_eq!(rows[0].words[1].time_ms, 1200);
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(meliora_library::db::lyrics_for_track(&pool, item.id).await.unwrap().as_deref(), cached);
        }
    }

    #[tokio::test]
    async fn player_reads_word_times_from_tags_behind_a_flattened_local_lrc() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use crate::ui::lyrics::Lyrics;
        let (dir, pool) = meliora_library::testing::create_test_pool("local-lyric-recovery").await;
        let timed = "[00:01.238]<0,220>サン<220,310>プル\n[00:03.001]<0,120>Sample <125,80>A";
        let side = "[00:01.23]サンプル\n[00:01.23]样本\n[00:01.23]sanpuru\n[00:03.00]Sample A\n[00:03.00]样本甲";
        for (index, name) in ["fixture.flac", "fixture.mp3"].into_iter().enumerate() {
            let path = dir.join(&format!("{index}-{name}"));
            let lrc = path.with_extension("lrc");
            fs::write(&path, fixture(name)).unwrap();
            let snapshot = read_track(17, &path).unwrap();
            let raw = format!("[awlrc:awlrc:{}]", STANDARD.encode(timed));
            save_matched_lyrics(&snapshot, raw).unwrap();
            fs::write(&lrc, side).unwrap();
            let before = fs::read(&path).unwrap();
            let (original, parsed) = Lyrics::load_lyrics_off_thread(&pool, path.clone()).await;
            let rows = parsed.unwrap();
            assert_eq!(original.as_deref(), Some(side));
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].text.as_str(), "サンプル");
            assert_eq!(rows[0].words[1].time_ms, 1458);
            assert_eq!(rows[0].romanization.as_deref(), Some("sanpuru"));
            assert_eq!(rows[1].text.as_str(), "Sample A");
            assert_eq!(rows[1].words[1].time_ms, 3126);
            assert_eq!(rows[1].translation.as_deref(), Some("样本甲"));
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(fs::read_to_string(lrc).unwrap(), side);
        }
    }

    #[test]
    fn verified_cover_and_text_save_replace_only_front_picture() {
        let dir=TestDir::new("listenfree-metadata-cover");
        let mut png=std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(48,48,image::Rgb([15,70,180])))
            .write_to(&mut png,image::ImageFormat::Png).unwrap();
        let artwork=super::super::metadata_artwork::StagedArtwork::stage_at(png.get_ref(),dir.path()).unwrap();
        let staged_path=artwork.path.clone();
        for name in ["fixture.flac","fixture.mp3"] {
            let path=dir.join(name);fs::write(&path,fixture(name)).unwrap();
            let snap=read_track(71,&path).unwrap();let before=lofty::read_from_path(&path).unwrap();
            let mut draft=EditorDraft::from_data(&snap.data);
            draft.set_field(EditorField::Title,"Matched metadata".into());
            draft.replace_artwork(Some(EditorArtworkRef::ImagePath(staged_path.to_str().unwrap().into())));
            let original=fs::read(&path).unwrap();
            assert!(save_track(&snap,&draft).is_err());
            assert_eq!(fs::read(&path).unwrap(),original);
            assert!(save_track_with_artwork(&snap,&draft,Some(&artwork)).unwrap());
            let got=lofty::read_from_path(&path).unwrap();
            let pictures=got.primary_tag().unwrap().pictures();
            assert_eq!(pictures.iter().filter(|p|p.pic_type()==lofty::picture::PictureType::CoverFront).count(),1);
            assert_eq!(pictures.iter().find(|p|p.pic_type()==lofty::picture::PictureType::CoverFront).unwrap().data(),png.get_ref().as_slice());
            let non_front=|tag:&Tag|tag.pictures().iter().filter(|p|p.pic_type()!=lofty::picture::PictureType::CoverFront).cloned().collect::<Vec<_>>();
            assert_eq!(non_front(before.primary_tag().unwrap()),non_front(got.primary_tag().unwrap()));
            assert_eq!(read_track(71,&path).unwrap().data.fields.title,"Matched metadata");
        }
        drop(artwork);assert!(!staged_path.exists());
    }

    #[test]
    fn draft_cannot_save_to_other_track_or_path() {
        let dir = TestDir::new("listenfree-tag-identity");
        let first = dir.join("fixture.flac");
        let second = dir.join("othertag.flac");
        let bytes = fixture("fixture.flac");
        fs::write(&first, &bytes).unwrap();
        fs::write(&second, &bytes).unwrap();
        let snap = read_track(1, &first).unwrap();
        let other = read_track(2, &second).unwrap();
        let mut draft = EditorDraft::from_data(&other.data);
        draft.set_field(EditorField::Title, "wrong".into());
        assert!(save_track(&snap, &draft).is_err());
        assert_eq!(fs::read(&first).unwrap(), bytes);
        assert_eq!(fs::read(&second).unwrap(), bytes);
    }

    #[test]
    fn canonical_verbatim_path_reads_saves_and_extracts_embedded_lyrics() {
        let dir = TestDir::new("listenfree-verbatim-path");
        let raw_path = dir.join("fixture.flac");
        fs::write(&raw_path, fixture("fixture.flac")).unwrap();
        // On Windows `fs::canonicalize` returns a `\\?\<Drive>:\...` verbatim path,
        // matching the exact `track.location` stored in SQLite by the library scanner.
        let canonical = fs::canonicalize(&raw_path).unwrap();
        let snap = read_track(42, &canonical).unwrap();
        assert!(snap.can_save);
        assert_eq!(snap.data.path, canonical.to_str().unwrap());
        let mut draft = EditorDraft::from_data(&snap.data);
        let timed = "[00:01.000]<0,200>Ver<200,300>batim";
        draft.set_field(EditorField::Title, "Verbatim Title".into());
        draft.set_field(EditorField::Lyrics, timed.into());
        assert!(save_track(&snap, &draft).unwrap());
        let after = read_track(42, &canonical).unwrap();
        assert_eq!(after.data.fields.title, "Verbatim Title");
        assert_eq!(embedded_lyrics(&canonical).unwrap(), timed);
        assert_eq!(playback_embedded_lyrics(&canonical).as_deref(), Some(timed));
    }

    #[test]
    fn two_phase_stage_succeeds_while_reader_lease_held_and_commits_after_release() {
        let dir = TestDir::new("listenfree-two-phase-lease");
        let path = dir.join("fixture.flac");
        fs::write(&path, fixture("fixture.flac")).unwrap();
        let snap = read_track(55, &path).unwrap();
        let mut draft = EditorDraft::from_data(&snap.data);
        draft.set_field(EditorField::Title, "Two-Phase Edited".into());

        // Simulate an active decoder or preloaded stream holding a shared read lease.
        let reader_lease = meliora_core::media::local_write_lease::reader(&path)
            .unwrap()
            .expect("local file lease");

        // Phase 1 stages & verifies without needing exclusive lease.
        let staged = stage_save(&snap, &draft, None, false)
            .unwrap()
            .expect("dirty draft must stage");

        // Phase 2 reports Busy while the read lease is still held and preserves temp stage.
        assert!(matches!(commit_staged(&staged), Err(CommitError::Busy)));
        assert_eq!(read_track(55, &path).unwrap().data.fields.title, snap.data.fields.title);

        // Once playback drops the read lease, Phase 2 commits the already-staged file.
        drop(reader_lease);
        commit_staged(&staged).unwrap();
        drop(staged);

        assert_eq!(read_track(55, &path).unwrap().data.fields.title, "Two-Phase Edited");
        assert!(fs::read_dir(dir.path())
            .unwrap()
            .all(|item| !item.unwrap().file_name().to_string_lossy().starts_with(".listenfree-edit-")));
    }
}
