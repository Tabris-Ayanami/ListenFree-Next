//! Original PortableSession::songKey/openTrack/replaceQueueWithList semantics.
use super::{Path, PathBuf, QueueItemData};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum SongIdentity {
    Local(PathBuf),
    DirectUrl(PathBuf),
    #[cfg(feature = "online_sources")]
    Source { script_id: String, source: String, track_id: String },
    #[cfg(feature = "online_sources")]
    OtherOnline(super::OnlineIdentity),
    #[cfg(feature = "online_sources")]
    AuthorizedSource(PathBuf),
}

/// Lexical normalization only, never canonicalize/probe thousands of files.
/// Preserve exact non-Unicode paths rather than replacing invalid units. On
/// Windows, compare case-insensitively like the original QDir casefolded key.
fn local_path_key(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    };
    let mut clean = PathBuf::new();
    for part in absolute.components() {
        use std::path::Component;
        match part {
            Component::CurDir => {},
            Component::ParentDir if clean.file_name().is_some() => { clean.pop(); },
            Component::ParentDir if clean.has_root() => {},
            component => clean.push(component.as_os_str()),
        }
    }
    #[cfg(windows)]
    if let Some(s) = clean.to_str() {
        // QFileInfo absoluteFilePath/QDir::fromNativeSeparators/case folding.
        // A verbatim prefix is not a distinct song for a normal drive/UNC path.
        let s = s.strip_prefix(r"\\?\UNC\")
            .map(|rest| format!(r"\\{rest}"))
            .or_else(|| s.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1)==Some(&b':')).map(str::to_owned))
            .unwrap_or_else(|| s.to_owned());
        return PathBuf::from(s.replace('/', "\\").to_lowercase());
    }
    clean
}

pub(crate) fn key(item: &QueueItemData) -> Option<SongIdentity> {
    #[cfg(feature = "online_sources")]
    if let Some(identity) = item.online_identity() {
        return Some(match identity {
            super::OnlineIdentity::AuthorizedLx(track) =>
                SongIdentity::AuthorizedSource(track.queue_marker()),
            super::OnlineIdentity::AuthorizedBili(track) => SongIdentity::AuthorizedSource(track.queue_marker()),
            super::OnlineIdentity::AuthorizedRadio(track) => SongIdentity::AuthorizedSource(track.queue_marker()),
            super::OnlineIdentity::ListenFreeSource { script_id, source, track_id, .. } =>
                SongIdentity::Source { script_id: script_id.clone(), source: source.to_ascii_lowercase(), track_id: track_id.clone() },
            other => SongIdentity::OtherOnline(other.clone()),
        });
    }
    let path = item.get_path();
    if path.as_os_str().is_empty() {
        return None;
    }
    // Do not rewrite signed direct media URLs or let them inherit source
    // authority. Exact direct URLs are safe until a provider identity exists.
    if meliora_core::media::is_http_path(path) {
        return Some(SongIdentity::DirectUrl(path.clone()));
    }
    Some(SongIdentity::Local(local_path_key(path)))
}

/// Preserve the displayed order, dedup by actual song identity (not metadata).
/// None if selection isn't in the context: caller can append/open it instead.
pub(crate) fn deduplicate_for_selection(
    items: Vec<QueueItemData>, selected: &QueueItemData,
) -> Option<(Vec<QueueItemData>, usize)> {
    let selected_key = key(selected)?;
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    let mut position = None;
    for item in items {
        let Some(identity) = key(&item) else { continue; };
        let matches = identity == selected_key;
        if seen.insert(identity) {
            if matches { position = Some(out.len()); }
            out.push(item);
        }
    }
    position.map(|i| (out, i))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(path: &str, id:i64) -> QueueItemData {
        QueueItemData::new(PathBuf::from(path), Some(id), None)
    }
    #[test]
    fn lexical_path_and_identity_not_metadata() {
        let a = q("sample/a.flac", 1);
        let b = q("sample/other/../a.flac", 2);
        let c = q("sample/b.flac", 1);
        assert_eq!(key(&a), key(&b));
        assert_ne!(key(&a), key(&c));
        let (items, idx) = deduplicate_for_selection(vec![a.clone(), b.clone(), c.clone()], &c).unwrap();
        assert_eq!(items.len(),2);
        assert_eq!(idx,1);
        assert_eq!(items[0].uid(),a.uid());
        assert!(deduplicate_for_selection(vec![a], &c).is_none());
    }
    #[test]
    fn direct_urls_never_collide_with_local_or_different_signatures() {
        let a = q("https://example.invalid/a?signature=X", 1);
        let b = q("https://example.invalid/a?signature=Y", 1);
        assert_ne!(key(&a),key(&b));
        assert_ne!(key(&a),key(&q("sample/a.flac",1)));
    }
    #[cfg(windows)]
    #[test]
    fn windows_case_and_verbatim_identity() {
        let a=q(r"C:\Music\A.flac",1);
        let b=q(r"c:/music/a.flac",2);
        let c=q(r"\\?\C:\MUSIC\A.flac",3);
        assert_eq!(key(&a),key(&b));
        assert_eq!(key(&c),key(&b));
    }
    #[cfg(unix)]
    #[test]
    fn non_unicode_and_distinct_case_preserved() {
        use std::os::unix::ffi::OsStrExt;
        let a=QueueItemData::new(Path::new(std::ffi::OsStr::from_bytes(b"/tmp/a\xff")).to_owned(),None,None);
        let b=QueueItemData::new(Path::new(std::ffi::OsStr::from_bytes(b"/tmp/a\xfe")).to_owned(),None,None);
        assert_ne!(key(&a),key(&b));
        assert_ne!(key(&q("/tmp/a.flac",1)),key(&q("/tmp/A.flac",1)));
    }
    #[cfg(feature="online_sources")]
    #[test]
    fn stable_source_song_is_independent_of_quality_and_url_but_scoped_to_script() {
        let item=|script:&str,quality:&str,url:&str| q(url,1).with_online_identity(super::super::OnlineIdentity::ListenFreeSource {
            script_id:script.into(), source:"wy".into(), track_id:"42".into(),quality:quality.into()
        });
        let a=item("A","128k","https://example.invalid/a");
        let b=item("A","flac","https://example.invalid/b");
        let c=item("B","flac","https://example.invalid/b");
        assert_eq!(key(&a),key(&b));
        assert_ne!(key(&b),key(&c));
    }
}
