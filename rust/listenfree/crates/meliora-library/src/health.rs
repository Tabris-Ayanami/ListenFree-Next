//! Read-only library health snapshot. Index evidence is never confused with
//! a fresh tag read or a network lyric lookup. No artwork or audio bytes are
//! loaded, and path checks run in bounded batches off the UI thread.
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}},
};

const BATCH: i64 = 256;
pub const PAGE_SIZE: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HealthFilter {
    #[default]
    All,
    Artist,
    Album,
    Artwork,
    Lyrics,
    MissingFile,
    UnknownFile,
}
impl HealthFilter {
    pub const ALL: [Self; 7] = [
        Self::All, Self::Artist, Self::Album, Self::Artwork,
        Self::Lyrics, Self::MissingFile, Self::UnknownFile,
    ];
    fn bit(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Artist => 1,
            Self::Album => 2,
            Self::Artwork => 4,
            Self::Lyrics => 8,
            Self::MissingFile => 16,
            Self::UnknownFile => 32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthIssue {
    pub track_id: i64,
    flags: u8,
}
impl HealthIssue {
    pub fn has(self, filter: HealthFilter) -> bool {
        if filter == HealthFilter::All { self.flags != 0 }
        else { self.flags & filter.bit() != 0 }
    }
}

#[derive(Debug, Default)]
pub struct HealthReport {
    pub scanned: usize,
    issue_rows: Vec<HealthIssue>,
    counts: [usize; 7],
}
impl HealthReport {
    fn push(&mut self, issue: HealthIssue) {
        self.scanned += 1;
        if issue.flags != 0 {
            for (i, filter) in HealthFilter::ALL.into_iter().enumerate() {
                if issue.has(filter) { self.counts[i] += 1; }
            }
            self.issue_rows.push(issue);
        }
    }
    pub fn count(&self, filter: HealthFilter) -> usize {
        self.counts[HealthFilter::ALL.iter().position(|f| *f == filter).unwrap_or(0)]
    }
    pub fn page_count(&self, filter: HealthFilter) -> usize {
        self.count(filter).div_ceil(PAGE_SIZE).max(1)
    }
    pub fn page(&self, filter: HealthFilter, page: usize) -> Vec<HealthIssue> {
        self.issue_rows.iter().copied()
            .filter(|row| row.has(filter))
            .skip(page.saturating_mul(PAGE_SIZE))
            .take(PAGE_SIZE).collect()
    }
}

#[derive(Debug)]
pub enum HealthError {
    Cancelled,
    Database(sqlx::Error),
    Worker,
}
impl From<sqlx::Error> for HealthError {
    fn from(value: sqlx::Error) -> Self { Self::Database(value) }
}

#[derive(sqlx::FromRow)]
struct IndexedRow {
    id: i64,
    location: String,
    no_artist: bool,
    no_album: bool,
    no_art: bool,
    no_lyrics: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileStatus { Present, Missing, Unknown }

fn file_status(path: &Path) -> FileStatus {
    if !path.is_absolute() { return FileStatus::Unknown; }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // Don't turn an offline server/UNC share into "missing music", or
        // block a local health check on an unbounded network filesystem call.
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
                return FileStatus::Unknown;
            }
        }
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 { return FileStatus::Unknown; }
            }
            FileStatus::Present
        }
        // The parent must actually be readable; an absent drive/folder or
        // permission failure cannot distinguish an offline disk from deletion.
        Err(err) if err.kind() == ErrorKind::NotFound => {
            if path.parent().and_then(|p| fs::metadata(p).ok()).is_some_and(|m| m.is_dir()) {
                FileStatus::Missing
            } else { FileStatus::Unknown }
        }
        _ => FileStatus::Unknown,
    }
}
fn check_row(row: IndexedRow) -> HealthIssue {
    let mut flags = 0;
    for (set, kind) in [
        (row.no_artist, HealthFilter::Artist),
        (row.no_album, HealthFilter::Album),
        (row.no_art, HealthFilter::Artwork),
        (row.no_lyrics, HealthFilter::Lyrics),
    ] { if set { flags |= kind.bit(); } }
    match file_status(Path::new(&row.location)) {
        FileStatus::Present => {}
        FileStatus::Missing => flags |= HealthFilter::MissingFile.bit(),
        FileStatus::Unknown => flags |= HealthFilter::UnknownFile.bit(),
    }
    HealthIssue { track_id: row.id, flags }
}

/// The caller retains the existing scanner maintenance permit while this
/// async task is alive. A read transaction gives a stable index snapshot;
/// no filesystem operation runs while holding the UI thread.
pub async fn check_library(
    pool: &SqlitePool,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
) -> Result<HealthReport, HealthError> {
    let mut tx = pool.begin().await?;
    let mut report = HealthReport::default();
    let mut next_id = i64::MIN;
    loop {
        if cancel.load(Ordering::Acquire) { return Err(HealthError::Cancelled); }
        // Foreign-key existence only; no large artwork or lyric payloads are
        // copied to Rust. Credits can come from either an indexed artist name
        // or a track_artist association, not an album-level fallback.
        let rows: Vec<IndexedRow> = sqlx::query_as(
            "SELECT t.id,t.location,
                (NULLIF(trim(t.artist_names),'') IS NULL AND NOT EXISTS (
                    SELECT 1 FROM track_artist ta JOIN artist ar ON ar.id=ta.artist_id
                    WHERE ta.track_id=t.id AND NULLIF(trim(ar.name),'') IS NOT NULL)) AS no_artist,
                (al.id IS NULL OR NULLIF(trim(al.title),'') IS NULL) AS no_album,
                (ta.id IS NULL AND aa.id IS NULL) AS no_art,
                (ly.track_id IS NULL OR NULLIF(trim(ly.content,char(9)||char(10)||char(13)||' '),'') IS NULL) AS no_lyrics
             FROM track t LEFT JOIN album al ON t.album_id=al.id
             LEFT JOIN artwork ta ON ta.id=t.artwork_id
             LEFT JOIN artwork aa ON aa.id=al.artwork_id
             LEFT JOIN lyrics ly ON ly.track_id=t.id
             WHERE t.id >= ?1
             ORDER BY t.id LIMIT ?2"
        ).bind(next_id).bind(BATCH).fetch_all(&mut *tx).await?;
        if rows.is_empty() { break; }
        let last_id = rows.last().expect("nonempty batch").id;
        let flag = cancel.clone();
        let checked = tokio::task::spawn_blocking(move || {
            rows.into_iter().map(|row| {
                if flag.load(Ordering::Acquire) { Err(HealthError::Cancelled) }
                else { Ok(check_row(row)) }
            }).collect::<Result<Vec<_>,_>>()
        }).await.map_err(|_| HealthError::Worker)??;
        for row in checked { report.push(row); }
        progress.store(report.scanned, Ordering::Release);
        let Some(next) = last_id.checked_add(1) else { break; };
        next_id = next;
    }
    tx.commit().await?;
    if cancel.load(Ordering::Acquire) { Err(HealthError::Cancelled) } else { Ok(report) }
}

#[derive(Clone, Debug, sqlx::FromRow)]
struct PageTrack {
    id: i64,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    location: String,
}
#[derive(Clone, Debug)]
pub struct HealthDetail {
    pub issue: HealthIssue,
    pub track: Option<HealthTrack>,
}
#[derive(Clone, Debug)]
pub struct HealthTrack {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub location: PathBuf,
}
/// Fetch only the currently visible page and preserve report order. A removed
/// track remains a clearly unavailable snapshot row until a fresh check.
pub async fn load_details(pool: &SqlitePool, issues: Vec<HealthIssue>) -> sqlx::Result<Vec<HealthDetail>> {
    if issues.is_empty() { return Ok(Vec::new()); }
    let mut query = QueryBuilder::<Sqlite>::new(
        "SELECT t.id,t.title,t.artist_names AS artist,al.title AS album,t.location
         FROM track t LEFT JOIN album al ON t.album_id=al.id WHERE t.id IN ("
    );
    {
        let mut values = query.separated(",");
        for issue in &issues { values.push_bind(issue.track_id); }
    }
    query.push(")");
    let records = query.build_query_as::<PageTrack>().fetch_all(pool).await?;
    let mut records: HashMap<i64, PageTrack> = records.into_iter().map(|r|(r.id,r)).collect();
    Ok(issues.into_iter().map(|issue| HealthDetail {
        track: records.remove(&issue.track_id).map(|r| HealthTrack {
            title:r.title, artist:r.artist, album:r.album, location:r.location.into(),
        }), issue,
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::create_test_pool;
    use meliora_test_support::TestDir;

    #[test]
    fn file_existence_fails_closed_for_unavailable_parent() {
        let dir = TestDir::new("health-paths");
        let present = dir.join("present.wav");
        fs::write(&present,b"synthetic fixture").unwrap();
        assert_eq!(file_status(&present),FileStatus::Present);
        assert_eq!(file_status(&dir.join("missing.wav")),FileStatus::Missing);
        assert_eq!(file_status(&dir.join("not-mounted").join("file.wav")),FileStatus::Unknown);
        assert_eq!(file_status(Path::new("relative.wav")),FileStatus::Unknown);
    }

    #[test]
    fn counts_and_pages_do_not_count_same_issue_twice() {
        let mut report=HealthReport::default();
        for id in 0..100 {
            report.push(HealthIssue{track_id:id,flags:if id%2==0 { 1|8 } else { 0 }});
        }
        assert_eq!(report.scanned,100);
        assert_eq!(report.count(HealthFilter::All),50);
        assert_eq!(report.count(HealthFilter::Artist),50);
        assert_eq!(report.count(HealthFilter::Lyrics),50);
        assert_eq!(report.page(HealthFilter::All,0).len(),PAGE_SIZE);
        assert_eq!(report.page(HealthFilter::All,1).len(),10);
        assert_eq!(report.page(HealthFilter::Artwork,0).len(),0);
    }

    #[test]
    fn indexed_metadata_and_file_status_are_distinct_and_read_only() {
        meliora_core::RUNTIME.block_on(async {
            let (dir,pool)=create_test_pool("health-snapshot").await;
            let present=dir.join("present.wav");
            fs::write(&present,b"fixture").unwrap();
            let missing=dir.join("missing.wav");
            for (id,path) in [(1,&present),(2,&missing)] {
                sqlx::query("INSERT INTO track(id,title,title_sortable,duration,location) VALUES(?,'sample','sample',1,?)")
                    .bind(id).bind(path.to_string_lossy().to_string()).execute(&pool).await.unwrap();
            }
            sqlx::query("INSERT INTO lyrics(track_id,content) VALUES(1,'[00:00]Synthetic line')")
                .execute(&pool).await.unwrap();
            let report=check_library(&pool,Arc::new(AtomicBool::new(false)),Arc::new(AtomicUsize::new(0))).await.unwrap();
            assert_eq!(report.scanned,2);
            assert_eq!(report.count(HealthFilter::Artist),2);
            assert_eq!(report.count(HealthFilter::Album),2);
            assert_eq!(report.count(HealthFilter::Lyrics),1);
            assert_eq!(report.count(HealthFilter::MissingFile),1);
            let page=load_details(&pool,report.page(HealthFilter::MissingFile,0)).await.unwrap();
            assert_eq!(page.len(),1);assert_eq!(page[0].issue.track_id,2);
            assert!(page[0].track.is_some());
            assert_eq!(fs::read(present).unwrap(),b"fixture");
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM track").fetch_one(&pool).await.unwrap(),2);
        })
    }
}
