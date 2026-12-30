//! Production host for the existing original LyricsMatchPopup. Only the
//! explicitly selected and freshly reconnected source can return lyrics.
//! Search and preview never modify the local file; Accept fills the same
//! identity-bound editor draft, leaving the normal explicit Save workflow.
use super::track_editor::{TrackEditorDialog, model::EditorDraft};
use crate::ui::lyrics::{
    listenfree_match::{ListenFreeLyricsMatchDialog, model::*},
    lrc,
    matched_online::MatchedTarget,
};
use gpui::{App, AppContext, Context, Entity, WeakEntity};
use meliora_core::online_sources::{
    catalog_search::{self, CatalogCategory, CatalogItem, CatalogProvider},
    lx_resolver::{
        AuthorizedLxTrack, LxLyrics, LxQuality, ResolvedLxLyrics, fetch_public_lyrics,
        selection_for_lyrics,
    },
    metadata_catalog::{self, Seed, lyric_candidate_score},
};
use meliora_settings::SettingsGlobal;
use std::{cell::RefCell, collections::HashMap, path::Path, rc::Rc, sync::Arc};

const SOURCES: [(&str, &str, &str); 7] = [
    ("wy", "网易云音乐", "NetEase Cloud Music"),
    ("tx", "QQ 音乐", "QQ Music"),
    ("kg", "酷狗音乐", "KuGou"),
    ("kw", "酷我音乐", "Kuwo"),
    ("mg", "咪咕音乐", "Migu"),
    ("lrclib", "LRCLIB", "LRCLIB"),
    ("amll", "AMLL TTML", "AMLL TTML"),
];
const IMPLEMENTED: [CatalogProvider; 5] = [
    CatalogProvider::Netease, CatalogProvider::Tencent, CatalogProvider::Kugou,
    CatalogProvider::Kuwo, CatalogProvider::Migu,
];
const MAX_MATCHES_PER_PROVIDER: usize = 5;

struct VerifiedRow {
    lx_auth: Option<(AuthorizedLxTrack, ResolvedLxLyrics)>,
    candidate: LyricCandidate,
    lines: Vec<LyricPreviewLine>,
    raw: String,
}
impl VerifiedRow {
    fn current(&self) -> bool {
        self.lx_auth
            .as_ref()
            .is_none_or(|(key, result)| result.is_current(key))
    }
    fn lx_selection(&self) -> Option<&meliora_core::source_store::SourceSelection> {
        self.lx_auth.as_ref().map(|(key, _)| key.selection())
    }
}
#[derive(Clone)]
enum Target {
    Editor {
        editor: WeakEntity<TrackEditorDialog>,
        generation: u64,
        track_id: i64,
        path: String,
    },
    Online(MatchedTarget),
    Local {
        snapshot: Arc<super::track_editor_io::Snapshot>,
        selection: Option<meliora_core::source_store::SourceSelection>,
    },
}
struct Host {
    snapshot: LyricMatchSnapshot,
    target: Target,
    applying: bool,
    seed: Seed,
    rows: HashMap<String, VerifiedRow>,
    epoch: u64,
    preview_epoch: u64,
    search_abort: Option<tokio::task::AbortHandle>,
}
impl Drop for Host {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Host {
    fn current(&self, cx: &App) -> bool {
        match &self.target {
            Target::Editor {
                editor,
                generation,
                track_id,
                path,
            } => editor.upgrade().is_some_and(|e| {
                let s = e.read(cx).session();
                s.is_open()
                    && !s.is_saving()
                    && s.session_generation() == *generation
                    && s.draft()
                        .is_some_and(|d| d.matches_identity(*track_id, path))
            }),
            Target::Online(key) => online_target_matches(key, cx),
            Target::Local { snapshot, .. } => {
                local_target_matches(Path::new(&snapshot.data.path), cx)
            }
        }
    }
    fn matches(&self, generation: LyricMatchGeneration, cx: &App) -> bool {
        self.snapshot.open
            && !self.applying
            && generation == self.snapshot.generation
            && self.current(cx)
    }
    fn zh(&self) -> bool {
        self.snapshot.locale == LyricMatchLocale::ZhCn
    }
    fn msg(&self, zh: &str, en: &str) -> String {
        if self.zh() { zh.into() } else { en.into() }
    }
    fn cancel(&mut self) {
        if let Some(h) = self.search_abort.take() {
            h.abort();
        }
        self.epoch = self.epoch.wrapping_add(1);
    }
    fn clear_preview(&mut self, floor: LyricPreviewGeneration) {
        self.preview_epoch = self.preview_epoch.saturating_add(1).max(floor.0);
        self.snapshot.preview = LyricMatchPreview {
            generation: LyricPreviewGeneration(self.preview_epoch),
            ..Default::default()
        };
    }
    fn set_source(&mut self, id: &str, count: usize, state: String, detail: String) {
        if let Some(s) = self.snapshot.sources.iter_mut().find(|s| s.id == id) {
            s.count = count;
            s.done = true;
            s.state = state;
            s.detail = detail;
        }
    }
}
type Shared = Rc<RefCell<Host>>;
fn sync(
    d: &mut ListenFreeLyricsMatchDialog,
    h: &Shared,
    cx: &mut Context<ListenFreeLyricsMatchDialog>,
) {
    d.sync_snapshot(Arc::new(h.borrow().snapshot.clone()), cx);
}
fn provider_name(provider: CatalogProvider, zh: bool) -> String {
    SOURCES
        .iter()
        .find(|(id, _, _)| *id == provider.id())
        .map(|(_, cn, en)| if zh { *cn } else { *en })
        .unwrap_or(provider.id())
        .into()
}
fn query_is_safe(query: &str) -> bool {
    let q = query.trim();
    !q.is_empty()
        && q.chars().count() <= 200
        && !q.chars().any(char::is_control)
        && !q.starts_with('/')
        && !q.starts_with('\\')
        && !(q.as_bytes().get(1) == Some(&b':')
            && q.as_bytes()
                .get(2)
                .is_some_and(|b| matches!(b, b'/' | b'\\')))
        && !q.contains("://")
}
fn preview_lines(
    lyrics: &meliora_core::online_sources::lx_resolver::LxLyrics,
) -> (Vec<LyricPreviewLine>, Vec<String>) {
    if let Some(lines) = lrc::parse_authorized_lyrics(lyrics) {
        let mut features = vec![
            if lines.iter().any(|l| !l.words.is_empty()) {
                "逐字"
            } else {
                "逐行"
            }
            .to_owned(),
        ];
        if lines.iter().any(|l| l.translation.is_some()) {
            features.push("翻译".into());
        }
        if lines.iter().any(|l| l.romanization.is_some()) {
            features.push("罗马音".into());
        }
        (
            lines
                .into_iter()
                .map(|l| LyricPreviewLine {
                    time_ms: Some(l.time_ms),
                    text: l.text.to_string(),
                    translation: l.translation.map(|s| s.to_string()),
                    romanization: l.romanization.map(|s| s.to_string()),
                })
                .collect(),
            features,
        )
    } else {
        (
            lyrics
                .lyric
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| LyricPreviewLine {
                    text: line.to_owned(),
                    ..Default::default()
                })
                .collect(),
            vec!["纯文本".into()],
        )
    }
}
// Original lyric_matching.h: credits or instrumental/no-lyrics notices
// alone are not selectable lyrics. This operates exclusively on local text.
fn usable(lines: &[LyricPreviewLine]) -> bool {
    let credits = [
        "作词",
        "作曲",
        "编曲",
        "词",
        "曲",
        "演唱",
        "歌手",
        "制作人",
        "制作",
        "监制",
        "出品",
        "发行",
        "词曲",
        "lyrics",
        "lyric",
        "lyrics by",
        "composer",
        "artist",
        "title",
        "album",
        "written by",
    ];
    let missing = [
        "纯音乐",
        "此歌曲为没有填词的纯音乐",
        "此歌曲为纯音乐",
        "暂无歌词",
        "暂时没有歌词",
        "暂无滚动歌词",
        "没有歌词",
        "歌词暂缺",
        "无歌词",
        "未找到歌词",
        "歌词不存在",
        "instrumental",
        "instrumental only",
        "no lyrics",
        "no lyrics available",
        "no lyrics found",
        "lyrics unavailable",
        "lyrics not found",
        "lyrics not available",
    ];
    lines.iter().any(|row| {
        let t = row.text.trim().to_lowercase();
        if !t.chars().any(char::is_alphanumeric) || t.starts_with('[') && t.ends_with(']') {
            return false;
        }
        if let Some((prefix, _)) = t.split_once([':', '：']) {
            if credits.contains(&prefix.trim()) {
                return false;
            }
        }
        let stripped = t
            .trim_end_matches(['。', '.', '!', '！', ' '])
            .trim_end_matches("请欣赏")
            .trim_end_matches("请您欣赏")
            .trim_end_matches(['，', ',', ' ']);
        !missing.contains(&stripped)
    })
}
fn pack(lyrics: &meliora_core::online_sources::lx_resolver::LxLyrics) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let components = [
        ("awlrc", lyrics.word_timing.as_deref()),
        ("lrc", Some(lyrics.lyric.as_str())),
        ("tlrc", lyrics.translation.as_deref()),
        ("rlrc", lyrics.romanization.as_deref()),
    ];
    if components
        .iter()
        .enumerate()
        .all(|(i, (_, v))| i == 1 || v.is_none_or(str::is_empty))
    {
        return lyrics.lyric.clone();
    }
    let fields = components
        .into_iter()
        .filter_map(|(k, v)| {
            v.filter(|s| !s.is_empty())
                .map(|s| format!("{k}:{}", STANDARD.encode(s)))
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[awlrc:{fields}]\n{}", lyrics.lyric)
}
fn build_verified_row(
    key_id: String,
    lyric_source: String,
    source_label: String,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: Option<u64>,
    lyrics: &LxLyrics,
    lx_auth: Option<(AuthorizedLxTrack, ResolvedLxLyrics)>,
    score: u8,
    zh: bool,
) -> Option<VerifiedRow> {
    if let Some((key, result)) = lx_auth.as_ref()
        && !result.is_current(key)
    {
        return None;
    }
    let safe_text = |s: &str| {
        !s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    };
    if !safe_text(&lyrics.lyric)
        || [&lyrics.translation, &lyrics.romanization, &lyrics.word_timing]
            .into_iter()
            .flatten()
            .any(|text| !safe_text(text))
    {
        return None;
    }
    let (lines, mut features) = preview_lines(lyrics);
    if !usable(&lines) {
        return None;
    }
    if !zh {
        for f in &mut features {
            *f = match f.as_str() {
                "逐字" => "Word timing",
                "逐行" => "Line timing",
                "翻译" => "Translation",
                "罗马音" => "Romanization",
                _ => "Plain text",
            }
            .into();
        }
    }
    let raw = pack(lyrics);
    // Original editor accepts at most its own bounded input; never truncate a
    // timed bundle (which would corrupt base64 and timing).
    if raw.len() > 1024 * 1024 {
        return None;
    }
    let candidate = LyricCandidate {
        key: key_id,
        lyric_source,
        title: sanitize_single_line(title, MAX_TEXT_CHARS),
        artist: sanitize_single_line(artist, MAX_TEXT_CHARS),
        album: sanitize_single_line(album, MAX_TEXT_CHARS),
        duration: duration_ms
            .map(super::track_editor::model::format_duration_ms)
            .unwrap_or_default(),
        creator: String::new(),
        score,
        source_label,
        features,
        community_source_url: None,
    };
    Some(VerifiedRow {
        lx_auth,
        candidate,
        lines,
        raw,
    })
}

fn verified_catalog_row(
    item: &CatalogItem,
    lyrics: &LxLyrics,
    lx_auth: Option<(AuthorizedLxTrack, ResolvedLxLyrics)>,
    score: u8,
    zh: bool,
) -> Option<VerifiedRow> {
    build_verified_row(
        format!("{}:{}", item.provider.id(), item.id),
        item.provider.id().into(),
        provider_name(item.provider, zh),
        &item.title,
        &item.artist,
        &item.album,
        item.duration_ms,
        lyrics,
        lx_auth,
        score,
        zh,
    )
}

enum SearchUpdate {
    Failed(&'static str),
    Row(&'static str, VerifiedRow),
    Done(&'static str),
}
async fn search_provider(
    provider: CatalogProvider,
    query: String,
    seed: Seed,
    query_from_filename: bool,
    zh: bool,
    tx: tokio::sync::mpsc::UnboundedSender<SearchUpdate>,
) {
    let source_id = provider.id();
    let selection = selection_for_lyrics(provider);
    let Ok(page) = catalog_search::search(provider, CatalogCategory::Songs, &query, 1).await else {
        let _ = tx.send(SearchUpdate::Failed(source_id));
        return;
    };
    let mut ranked = page
        .rows
        .into_iter()
        .filter_map(|row| {
            let score = lyric_candidate_score(
                &seed,
                &query,
                query_from_filename,
                &row.title,
                &row.artist,
                &row.album,
                row.duration_ms,
            )?;
            Some((score, row))
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    // Prefer an active LX script when available; otherwise fall back directly to
    // the built-in public lyric fetcher so local tracks and metadata editing
    // never require an imported LX playback script.
    for (score, item) in ranked.into_iter().take(MAX_MATCHES_PER_PROVIDER) {
        if tx.is_closed() {
            return;
        }
        let store = meliora_core::source_store::profile_store();
        let row = if let Some(sel) = selection.as_ref()
            && let Ok(key) = AuthorizedLxTrack::from_catalog(sel.clone(), &item, LxQuality::Lossless)
            && let Ok(result) = key.resolve_lyrics(&store, &item).await
        {
            let lyrics = LxLyrics {
                lyric: result.lyrics.lyric.clone(),
                translation: result.lyrics.translation.clone(),
                romanization: result.lyrics.romanization.clone(),
                word_timing: result.lyrics.word_timing.clone(),
            };
            verified_catalog_row(&item, &lyrics, Some((key, result)), score, zh)
        } else if let Ok(lyrics) = fetch_public_lyrics(&item).await {
            verified_catalog_row(&item, &lyrics, None, score, zh)
        } else {
            None
        };
        if let Some(row) = row {
            if tx.send(SearchUpdate::Row(source_id, row)).is_err() {
                return;
            }
        }
    }
    let _ = tx.send(SearchUpdate::Done(source_id));
}

async fn search_lrclib_provider(
    query: String,
    seed: Seed,
    query_from_filename: bool,
    zh: bool,
    tx: tokio::sync::mpsc::UnboundedSender<SearchUpdate>,
) {
    let Ok(items) = metadata_catalog::search_lrclib(&query, &seed).await else {
        let _ = tx.send(SearchUpdate::Failed("lrclib"));
        return;
    };
    let mut ranked = items
        .into_iter()
        .filter(|c| !c.instrumental)
        .filter_map(|c| {
            let lyric_text = c
                .synced_lyrics
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| c.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty()))?;
            let score = lyric_candidate_score(
                &seed,
                &query,
                query_from_filename,
                &c.title,
                &c.artist,
                &c.album,
                c.duration_ms,
            )?;
            // Slight bonus for timestamped synced lyrics over plain text.
            let synced_bonus = u8::from(c.synced_lyrics.is_some());
            Some((score.saturating_add(synced_bonus).min(100), lyric_text.to_owned(), c))
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
    for (score, lyric_text, cand) in ranked.into_iter().take(MAX_MATCHES_PER_PROVIDER) {
        if tx.is_closed() {
            return;
        }
        let lyrics = LxLyrics {
            lyric: lyric_text,
            translation: None,
            romanization: None,
            word_timing: None,
        };
        if let Some(row) = build_verified_row(
            format!("lrclib:{}", cand.id),
            "lrclib".into(),
            "LRCLIB".into(),
            &cand.title,
            &cand.artist,
            &cand.album,
            cand.duration_ms,
            &lyrics,
            None,
            score,
            zh,
        ) {
            if tx.send(SearchUpdate::Row("lrclib", row)).is_err() {
                return;
            }
        }
    }
    let _ = tx.send(SearchUpdate::Done("lrclib"));
}
fn start_search(
    d: &mut ListenFreeLyricsMatchDialog,
    h: &Shared,
    query: String,
    cx: &mut Context<ListenFreeLyricsMatchDialog>,
) {
    if !query_is_safe(&query) {
        {
            let mut s = h.borrow_mut();
            if !s.snapshot.open || !s.current(cx) {
                return;
            }
            s.cancel();
            s.clear_preview(d.next_host_preview_generation());
            s.rows.clear();
            s.snapshot.candidates.clear();
            s.snapshot.error = Some(s.msg(
                "请输入歌曲标题或艺术家，不接受本机文件路径",
                "Enter a title or artist, not a local path.",
            ));
            s.snapshot.busy = false;
            let status = s.msg("已停止", "Stopped");
            for source in &mut s.snapshot.sources {
                if !source.done {
                    source.done = true;
                    source.state = status.clone();
                }
            }
        }
        sync(d, h, cx);
        return;
    }
    let (epoch, seed, from_filename, zh) = {
        let mut h = h.borrow_mut();
        if !h.snapshot.open || !h.current(cx) {
            return;
        }
        h.cancel();
        h.clear_preview(d.next_host_preview_generation());
        h.rows.clear();
        h.snapshot.candidates.clear();
        h.snapshot.error = None;
        h.snapshot.busy = true;
        let zh = h.zh();
        for state in &mut h.snapshot.sources {
            state.count = 0;
            let active = IMPLEMENTED.iter().any(|p| p.id() == state.id.as_str())
                || state.id == "lrclib";
            state.done = !active;
            state.state = if state.done {
                if zh { "待接入" } else { "Not implemented" }
            } else {
                if zh { "搜索中" } else { "Searching" }
            }
            .into();
            state.detail.clear();
        }
        (
            h.epoch,
            h.seed.clone(),
            h.snapshot.seed.query_from_filename,
            zh,
        )
    };
    sync(d, h, cx);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let job = meliora_core::RUNTIME.spawn(async move {
        let lrclib_fut = search_lrclib_provider(
            query.clone(),
            seed.clone(),
            from_filename,
            zh,
            tx.clone(),
        );
        let chinese_fut = futures::future::join_all(IMPLEMENTED.into_iter().map(|provider| {
            search_provider(provider, query.clone(), seed.clone(), from_filename, zh, tx.clone())
        }));
        tokio::join!(chinese_fut, lrclib_fut);
    });
    h.borrow_mut().search_abort = Some(job.abort_handle());
    let state = h.clone();
    cx.spawn(async move |this,cx|{
        while let Some(update)=rx.recv().await {
            let _=this.update(cx,|dialog,cx|{
                {
                    let mut h=state.borrow_mut();
                    if h.epoch!=epoch||!h.snapshot.open||!h.current(cx){return;}
                    match update {
                        SearchUpdate::Failed(id)=>{
                            let status=h.msg("目录请求失败","Catalog request failed");
                            h.set_source(id,0,status,String::new());
                        }
                        SearchUpdate::Row(id,row)=>{
                            if !row.current(){return;}
                            h.snapshot.candidates.push(row.candidate.clone());
                            h.snapshot.candidates.sort_by_key(|c|std::cmp::Reverse(c.score));
                            h.rows.insert(row.candidate.key.clone(),row);
                            let count=h.snapshot.candidates.iter().filter(|r|r.lyric_source==id).count();
                            if let Some(s)=h.snapshot.sources.iter_mut().find(|s|s.id==id){s.count=count;}
                        }
                        SearchUpdate::Done(id)=>{
                            let count=h.snapshot.candidates.iter().filter(|r|r.lyric_source==id).count();
                            let status=h.msg("完成","Done");h.set_source(id,count,status,String::new());
                        }
                    }
                }
                sync(dialog,&state,cx);
            });
        }
        let _=job.await;
        let _=this.update(cx,|dialog,cx|{
            {let mut h=state.borrow_mut();if h.epoch!=epoch||!h.snapshot.open||!h.current(cx){return;}
                h.search_abort=None;h.snapshot.busy=false;
                if h.rows.is_empty(){h.snapshot.error=Some(h.msg("没有找到可用歌词，请尝试调整关键词","No usable lyrics found. Try adjusting the search query."));}}
            sync(dialog,&state,cx);
        });
    }).detach();
}
fn dismiss(
    d: &mut ListenFreeLyricsMatchDialog,
    h: &Shared,
    cx: &mut Context<ListenFreeLyricsMatchDialog>,
) {
    {
        let mut h = h.borrow_mut();
        h.cancel();
        h.clear_preview(d.next_host_preview_generation());
        h.snapshot.open = false;
        h.snapshot.busy = false;
        h.rows.clear();
    }
    sync(d, h, cx);
}
fn event(
    d: &mut ListenFreeLyricsMatchDialog,
    h: &Shared,
    event: LyricMatchEvent,
    cx: &mut Context<ListenFreeLyricsMatchDialog>,
) {
    match event {
        LyricMatchEvent::Search { query, generation } => {
            let allowed = h.borrow().matches(generation, cx);
            if allowed {
                start_search(d, h, query, cx);
            }
        }
        LyricMatchEvent::Stop { generation } => {
            {
                let mut s = h.borrow_mut();
                if !s.matches(generation, cx) {
                    return;
                }
                s.cancel();
                s.snapshot.busy = false;
                let status = s.msg("已停止", "Stopped");
                for source in &mut s.snapshot.sources {
                    if !source.done {
                        source.done = true;
                        source.state = status.clone();
                    }
                }
            }
            sync(d, h, cx);
        }
        LyricMatchEvent::Preview {
            candidate_key,
            generation,
        } => {
            {
                let mut s = h.borrow_mut();
                if !s.matches(generation, cx) {
                    return;
                }
                s.clear_preview(d.next_host_preview_generation());
                if let Some(lines) = s
                    .rows
                    .get(&candidate_key)
                    .filter(|r| r.current())
                    .map(|r| r.lines.clone())
                {
                    s.snapshot.preview = LyricMatchPreview {
                        generation: LyricPreviewGeneration(s.preview_epoch),
                        candidate_key: Some(candidate_key),
                        has_applicable_lyrics: true,
                        lines,
                    };
                } else {
                    s.snapshot.error = Some(s.msg(
                        "歌词授权已失效，请重新搜索",
                        "Lyric authorization expired; search again.",
                    ));
                }
            }
            sync(d, h, cx);
        }
        LyricMatchEvent::Accept {
            key,
            preview_generation,
            generation,
            into_editor,
        } => {
            let (target, raw, row_selection) = {
                let s = h.borrow();
                if into_editor != s.snapshot.into_editor
                    || !s.matches(generation, cx)
                    || s.snapshot.preview.generation != preview_generation
                    || s.snapshot.preview.candidate_key.as_deref() != Some(&key)
                {
                    return;
                }
                let Some(row) = s.rows.get(&key).filter(|r| r.current()) else {
                    return;
                };
                if let Target::Online(target) = &s.target {
                    if let Some(sel) = row.lx_selection()
                        && sel != target.source_selection()
                    {
                        return;
                    }
                }
                if let Target::Local {
                    selection: Some(expected_sel),
                    ..
                } = &s.target
                {
                    if let Some(sel) = row.lx_selection()
                        && sel != expected_sel
                    {
                        return;
                    }
                }
                (
                    s.target.clone(),
                    row.raw.clone(),
                    row.lx_selection().cloned(),
                )
            };
            match target {
                Target::Editor {
                    editor,
                    generation,
                    track_id,
                    path,
                } => {
                    if let Some(editor) = editor.upgrade() {
                        if editor.update(cx, |e, cx| {
                            e.apply_lyrics_match(track_id, &path, generation, raw, cx)
                        }) {
                            dismiss(d, h, cx);
                        }
                    }
                }
                Target::Local {
                    snapshot,
                    selection,
                } => {
                    let state = h.clone();
                    {
                        let mut s = h.borrow_mut();
                        s.applying = true;
                        s.cancel();
                        s.snapshot.busy = false;
                        s.snapshot.capabilities.apply = false;
                        s.snapshot.capabilities.search = false;
                        s.snapshot.capabilities.preview = false;
                    }
                    sync(d, h, cx);
                    let path = std::path::PathBuf::from(&snapshot.data.path);
                    let pool = cx.global::<crate::ui::app::Pool>().0.clone();
                    cx.spawn(async move|this,cx|{
                        let result=meliora_core::RUNTIME.spawn(async move{
                            let _ = selection;
                            if let Some(expected_sel) = row_selection {
                                let selected=meliora_core::source_store::current_selection(&meliora_core::source_store::profile_store()).ok().flatten();
                                if selected.as_ref()!=Some(&expected_sel){return false;}
                            }
                            super::pending_local_lyrics::enqueue(&pool,&snapshot,&raw).await.is_ok()
                        }).await.unwrap_or(false);
                        if result {
                            let _=cx.update(move|cx|{
                                crate::ui::lyrics::refresh_matched_local(&path,cx);
                                super::pending_local_lyrics::pump(cx);
                                meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::success(
                                    cntp_i18n::tr!("LF_LOCAL_LYRIC_PENDING","Lyrics matched. Embedded tags will be saved after the decoder releases the file.")));
                            });
                        }
                        let _=this.update(cx,|dialog,cx|{
                            if result{
                                dismiss(dialog,&state,cx);
                            }else{
                                {let mut h=state.borrow_mut();h.applying=false;
                                h.snapshot.capabilities.apply=true;h.snapshot.capabilities.search=true;
                                h.snapshot.capabilities.preview=true;
                                h.snapshot.error=Some(h.msg("歌词保存任务创建失败，或音源授权已失效","Could not queue lyric saving, or source authorization changed."));}
                                sync(dialog,&state,cx);
                            }
                        });
                    }).detach();
                }
                Target::Online(target) => {
                    let state = h.clone();
                    {
                        let mut s = h.borrow_mut();
                        s.applying = true;
                        s.cancel();
                        s.snapshot.busy = false;
                        s.snapshot.capabilities.apply = false;
                        s.snapshot.capabilities.search = false;
                        s.snapshot.capabilities.preview = false;
                    }
                    sync(d, h, cx);
                    let path = target.queue_marker();
                    let pool = cx.global::<crate::ui::app::Pool>().0.clone();
                    cx.spawn(async move |this, cx| {
                        let result = meliora_core::RUNTIME
                            .spawn(async move {
                                let current = meliora_core::source_store::current_selection(
                                    &meliora_core::source_store::profile_store(),
                                )
                                .ok()
                                .flatten();
                                if current.as_ref() != Some(target.source_selection())
                                    || !target.playback_authorized()
                                {
                                    return false;
                                }
                                crate::ui::lyrics::matched_online::save(&pool, &target, &raw)
                                    .await
                                    .is_ok()
                            })
                            .await
                            .unwrap_or(false);
                        let _ = this.update(cx, |dialog, cx| {
                            if result {
                                cx.defer(move |cx| {
                                    crate::ui::lyrics::refresh_matched_online(&path, cx)
                                });
                                dismiss(dialog, &state, cx);
                            } else {
                                {
                                    let mut h = state.borrow_mut();
                                    h.applying = false;
                                    h.snapshot.capabilities.apply = true;
                                    h.snapshot.capabilities.search = true;
                                    h.snapshot.capabilities.preview = true;
                                    h.snapshot.error = Some(h.msg(
                                        "歌词保存失败或音源授权已变更",
                                        "Could not save lyrics or source authorization changed.",
                                    ));
                                }
                                sync(dialog, &state, cx);
                            }
                        });
                    })
                    .detach();
                }
            }
        }
        LyricMatchEvent::Dismiss { generation } => {
            let allowed = h.borrow().snapshot.generation == generation;
            if allowed {
                dismiss(d, h, cx);
            }
        }
        LyricMatchEvent::OpenCommunityOriginal { .. } => {} // not a supported provider; no unsafe URL
    }
}
pub(super) fn open(
    editor: &Entity<TrackEditorDialog>,
    draft: EditorDraft,
    duration_ms: u64,
    cx: &mut App,
) -> Entity<ListenFreeLyricsMatchDialog> {
    let session = editor.read(cx).session().session_generation();
    let mut title = clean(&draft.fields.title);
    let artist = clean(&draft.fields.artist);
    let query_from_filename = title.is_empty();
    if query_from_filename {
        title = Path::new(&draft.track_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .into();
    }
    let query = if query_from_filename {
        title.clone()
    } else {
        format!("{title} {artist}").trim().to_owned()
    };
    let seed = Seed {
        title,
        artist,
        album: clean(&draft.fields.album),
        duration_ms: Some(duration_ms),
    };
    let focus = editor.read(cx).lyric_return_focus(cx);
    open_target(
        Target::Editor {
            editor: editor.downgrade(),
            generation: session,
            track_id: draft.track_id,
            path: draft.track_path,
        },
        seed,
        query,
        query_from_filename,
        Some(focus),
        cx,
    )
}

fn clean(v: &str) -> String {
    let v = v.trim();
    if [
        "未知歌曲",
        "未知标题",
        "未知艺术家",
        "未知专辑",
        "Unknown",
        "Unknown Title",
        "Unknown Artist",
        "Unknown Album",
    ]
    .iter()
    .any(|s| v.eq_ignore_ascii_case(s))
    {
        String::new()
    } else {
        v.to_owned()
    }
}

fn online_target_matches(target: &MatchedTarget, cx: &App) -> bool {
    use crate::ui::models::{Models, PlaybackInfo};
    let path = target.queue_marker();
    if !*cx.global::<Models>().immersive.read(cx)
        || !meliora_core::online_sources::lx_resolver::lyric_match_probe_available()
        || !cx
            .global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .is_some_and(|t| t.get_path() == &path)
    {
        return false;
    }
    match target {
        MatchedTarget::Lx(key) => {
            crate::ui::lyrics::Lyrics::authorized_item(&path, cx).is_some_and(|(k, _)| k == *key)
        }
        MatchedTarget::Bili { track, .. } => {
            cx.global::<SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .bilibili_source_enabled
                && crate::ui::lyrics::Lyrics::authorized_bili_item(&path, cx)
                    .is_some_and(|(k, _)| k == *track)
        }
    }
}
fn local_candidate(path: &Path) -> bool {
    path.is_absolute()
        && !meliora_core::media::is_http_path(path)
        && path.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "flac" | "mp3" | "m4a" | "ogg" | "opus" | "wav" | "wv" | "ape"
            )
        })
}
fn local_target_matches(path: &Path, cx: &App) -> bool {
    use crate::ui::models::{Models, PlaybackInfo};
    local_candidate(path)
        && *cx.global::<Models>().immersive.read(cx)
        && cx
            .global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .is_some_and(|t| t.get_path() == path)
}
fn open_local(
    path: std::path::PathBuf,
    selection: Option<meliora_core::source_store::SourceSelection>,
    focus: Option<gpui::FocusHandle>,
    cx: &mut App,
) {
    if !local_target_matches(&path, cx) {
        return;
    }
    cx.defer(move |cx| {
        let Some(window) = crate::ui::app::find_main_window(cx) else {
            return;
        };
        let _ = window.update(cx, |main, _, cx| {
            if main
                .lyric_match
                .as_ref()
                .is_some_and(|d| d.read(cx).is_open())
                || main
                    .track_editor
                    .as_ref()
                    .is_some_and(|e| e.read(cx).session().is_open())
            {
                return;
            }
            main.lyric_direct_generation = main.lyric_direct_generation.wrapping_add(1);
            let generation = main.lyric_direct_generation;
            let pool = cx.global::<crate::ui::app::Pool>().0.clone();
            let query_path = path.clone();
            cx.spawn(async move |weak, cx| {
                let result = meliora_core::RUNTIME
                    .spawn(async move {
                        let id = meliora_library::db::get_track_by_path(&pool, &query_path)
                            .await
                            .ok()
                            .flatten()
                            .map_or(0, |t| t.id);
                        meliora_core::RUNTIME
                            .spawn_blocking(move || {
                                super::track_editor_io::read_track(id, &query_path)
                            })
                            .await
                            .ok()?
                            .ok()
                    })
                    .await
                    .ok()
                    .flatten();
                let _ = weak.update(cx, |main, cx| {
                    if main.lyric_direct_generation != generation
                        || !local_target_matches(&path, cx)
                    {
                        return;
                    }
                    let Some(snapshot) = result.filter(|s| s.can_save) else {
                        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
                            cntp_i18n::tr!(
                                "LF_LOCAL_LYRIC_UNWRITABLE",
                                "This local file cannot be safely tagged."
                            ),
                        ));
                        return;
                    };
                    let mut title = clean(&snapshot.data.fields.title);
                    let artist = clean(&snapshot.data.fields.artist);
                    let filename = title.is_empty();
                    if filename {
                        title = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_owned();
                    }
                    let mut query = if filename {
                        title.clone()
                    } else {
                        format!("{title} {artist}").trim().to_owned()
                    };
                    if !query_is_safe(&query) {
                        query.clear();
                    }
                    let seed = Seed {
                        title,
                        artist,
                        album: clean(&snapshot.data.fields.album),
                        duration_ms: Some(snapshot.duration_ms),
                    };
                    main.lyric_match = Some(open_target(
                        Target::Local {
                            snapshot: Arc::new(snapshot),
                            selection,
                        },
                        seed,
                        query,
                        filename,
                        focus,
                        cx,
                    ));
                    cx.notify();
                });
            })
            .detach();
        });
    });
}
pub(crate) fn match_available(cx: &App) -> bool {
    use crate::ui::models::{Models, PlaybackInfo};
    if !*cx.global::<Models>().immersive.read(cx) {
        return false;
    }
    let Some(track) = cx.global::<PlaybackInfo>().current_track.read(cx).as_ref() else {
        return false;
    };
    let path = track.get_path();
    if local_candidate(path) {
        return true;
    }
    if !meliora_core::online_sources::lx_resolver::lyric_match_probe_available() {
        return false;
    }
    crate::ui::lyrics::Lyrics::authorized_item(path, cx).is_some()
        || (cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .bilibili_source_enabled
            && crate::ui::lyrics::Lyrics::authorized_bili_item(path, cx).is_some())
}
pub(crate) fn open_current(focus: Option<gpui::FocusHandle>, cx: &mut App) {
    use crate::ui::models::PlaybackInfo;
    use meliora_core::online_sources::lx_resolver::selection_for_lyrics;
    let unavailable = |cx: &App| {
        let zh = cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .language
            .starts_with("zh")
            || cx
                .global::<SettingsGlobal>()
                .model
                .read(cx)
                .interface
                .language
                .is_empty();
        meliora_core::toasts::emit_toast(meliora_core::toasts::Toast::warning(
            (if zh {
                "曲目或歌词音源授权已失效，请重新连接"
            } else {
                "Track or lyric source authorization changed. Reconnect the source."
            })
            .to_owned()
            .into(),
        ));
    };
    let Some(track) = cx.global::<PlaybackInfo>().current_track.read(cx).as_ref() else {
        return;
    };
    let selection = IMPLEMENTED.into_iter().find_map(selection_for_lyrics);
    let path = track.get_path().clone();
    if local_candidate(&path) {
        open_local(path, selection, focus, cx);
        return;
    }
    let Some(selection) = selection else {
        unavailable(cx);
        return;
    };
    let path = path.as_path();
    let (target, item) = if let Some((key, display)) =
        crate::ui::lyrics::Lyrics::authorized_item(path, cx)
    {
        if key.selection() != &selection {
            unavailable(cx);
            return;
        }
        let item = key.catalog_from_display(&display);
        (MatchedTarget::Lx(key), item)
    } else if let Some((key, display)) = crate::ui::lyrics::Lyrics::authorized_bili_item(path, cx) {
        if !key.current() {
            unavailable(cx);
            return;
        }
        let item = key.catalog_from_display(&display);
        (
            MatchedTarget::Bili {
                track: key,
                lyric_source: selection,
            },
            item,
        )
    } else {
        return;
    };
    if !online_target_matches(&target, cx) {
        unavailable(cx);
        return;
    }
    let seed = Seed {
        title: clean(&item.title),
        artist: clean(&item.artist),
        album: clean(&item.album),
        duration_ms: item.duration_ms,
    };
    let mut query = format!("{} {}", seed.title, seed.artist).trim().to_owned();
    if !query_is_safe(&query) {
        query.clear();
    }
    cx.defer(move |cx| {
        if !online_target_matches(&target, cx) {
            return;
        }
        let Some(window) = crate::ui::app::find_main_window(cx) else {
            return;
        };
        let _ = window.update(cx, |main, _, cx| {
            if main
                .lyric_match
                .as_ref()
                .is_some_and(|d| d.read(cx).is_open())
                || main
                    .track_editor
                    .as_ref()
                    .is_some_and(|e| e.read(cx).session().is_open())
            {
                return;
            }
            main.lyric_match = Some(open_target(
                Target::Online(target),
                seed,
                query,
                false,
                focus,
                cx,
            ));
            cx.notify();
        });
    });
}

fn open_target(
    target: Target,
    source_seed: Seed,
    query: String,
    query_from_filename: bool,
    return_focus: Option<gpui::FocusHandle>,
    cx: &mut App,
) -> Entity<ListenFreeLyricsMatchDialog> {
    let into_editor = matches!(target, Target::Editor { .. });
    let seed = LyricMatchSeed {
        title: source_seed.title.clone(),
        artist: source_seed.artist.clone(),
        query: query.clone(),
        query_from_filename,
    };
    let dark = meliora_ui_core::canvas_background::is_dark_theme(cx);
    let settings = cx.global::<SettingsGlobal>().model.read(cx);
    let zh =
        settings.interface.language.starts_with("zh") || settings.interface.language.is_empty();
    let source_status = SOURCES
        .iter()
        .map(|(id, cn, en)| LyricSourceStatus {
            id: id.to_string(),
            label: if zh { *cn } else { *en }.into(),
            done: true,
            ..Default::default()
        })
        .collect();
    let snapshot = LyricMatchSnapshot {
        open: true,
        generation: LyricMatchGeneration(1),
        seed,
        into_editor,
        sources: source_status,
        capabilities: LyricMatchCapabilities {
            search: true,
            stop: true,
            preview: true,
            apply: true,
            open_community_original: false,
        },
        theme: if dark {
            LyricMatchTheme::Dark
        } else {
            LyricMatchTheme::Light
        },
        locale: if zh {
            LyricMatchLocale::ZhCn
        } else {
            LyricMatchLocale::EnUs
        },
        motion_enabled: !crate::ui::util::reduced_motion_enabled(cx),
        motion_style: if settings.interface.motion_style.is_bright() {
            LyricMatchMotionStyle::Bright
        } else {
            LyricMatchMotionStyle::Elegant
        },
        ..Default::default()
    };
    let state = Rc::new(RefCell::new(Host {
        snapshot: snapshot.clone(),
        target,
        applying: false,
        seed: source_seed,
        rows: HashMap::new(),
        epoch: 0,
        preview_epoch: 0,
        search_abort: None,
    }));
    let dialog = cx.new(|cx| {
        let mut d = ListenFreeLyricsMatchDialog::new(Arc::new(snapshot), cx);
        d.set_return_focus(return_focus);
        let release = state.clone();
        cx.on_release(move |_, _| {
            let mut h = release.borrow_mut();
            h.cancel();
            h.rows.clear();
            h.snapshot.open = false;
        })
        .detach();
        if !into_editor {
            let track = cx
                .global::<crate::ui::models::PlaybackInfo>()
                .current_track
                .clone();
            let active = cx.global::<crate::ui::models::Models>().immersive.clone();
            let track_state = state.clone();
            cx.observe(&track, move |dialog, _, cx| {
                let stale = {
                    let s = track_state.borrow();
                    s.snapshot.open && !s.current(cx)
                };
                if stale {
                    dismiss(dialog, &track_state, cx);
                }
            })
            .detach();
            let page_state = state.clone();
            cx.observe(&active, move |dialog, _, cx| {
                let stale = {
                    let s = page_state.borrow();
                    s.snapshot.open && !s.current(cx)
                };
                if stale {
                    dismiss(dialog, &page_state, cx);
                }
            })
            .detach();
        }
        let weak = cx.entity().downgrade();
        let state = state.clone();
        d.set_on_event(Rc::new(move |ev, _, cx| {
            let _ = weak.update(cx, |d, cx| event(d, &state, ev, cx));
        }));
        d
    });
    if query_is_safe(&query) {
        dialog.update(cx, |d, cx| start_search(d, &state, query, cx));
    }
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_match_uses_original_awlrc_bundle_and_preserves_time_and_auxiliary() {
        let lyric = meliora_core::online_sources::lx_resolver::LxLyrics {
            lyric: "[00:01.000]合成文本".into(),
            translation: Some("[00:01.000]synthetic".into()),
            romanization: Some("[00:01.000]he cheng".into()),
            word_timing: Some("[00:01.000]<3,100>合成<103,70>文本".into()),
        };
        let (lines, features) = preview_lines(&lyric);
        assert!(usable(&lines));
        assert!(features.contains(&"逐字".to_owned()));
        let raw = pack(&lyric);
        let rows = lrc::parse_awlrc_bundle(&raw).unwrap();
        assert_eq!(rows[0].words[0].time_ms, 1003);
        assert_eq!(rows[0].translation.as_deref(), Some("synthetic"));
        assert_eq!(rows[0].romanization.as_deref(), Some("he cheng"));
        assert!(query_is_safe("Synthetic Title"));
        assert!(!query_is_safe("F:\\private\\song.flac"));
        assert!(!query_is_safe("/private/song.flac"));
        assert!(!usable(&[
            LyricPreviewLine {
                text: "作词：合成作者".into(),
                ..Default::default()
            },
            LyricPreviewLine {
                text: "暂无歌词，请欣赏".into(),
                ..Default::default()
            }
        ]));
    }
}
