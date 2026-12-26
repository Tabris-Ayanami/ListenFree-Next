//! Production host for the existing original LyricsMatchPopup. Only the
//! explicitly selected and freshly reconnected source can return lyrics.
//! Search and preview never modify the local file; Accept fills the same
//! identity-bound editor draft, leaving the normal explicit Save workflow.
use super::track_editor::{TrackEditorDialog, model::EditorDraft};
use crate::ui::{
    lyrics::{
        listenfree_match::{ListenFreeLyricsMatchDialog, model::*},
        lrc,
    },
    theme::Theme,
};
use gpui::{App, AppContext, Context, Entity, WeakEntity};
use meliora_core::online_sources::{
    catalog_search::{self, CatalogCategory, CatalogItem, CatalogProvider},
    lx_resolver::{AuthorizedLxTrack, LxQuality, ResolvedLxLyrics, selection_for_lyrics},
    metadata_catalog::{Seed, lyric_candidate_score},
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
const IMPLEMENTED: [CatalogProvider; 2] = [CatalogProvider::Netease, CatalogProvider::Kuwo];
const MAX_MATCHES_PER_PROVIDER: usize = 5;

struct VerifiedRow {
    key: AuthorizedLxTrack,
    result: ResolvedLxLyrics,
    candidate: LyricCandidate,
    lines: Vec<LyricPreviewLine>,
    raw: String,
}
impl VerifiedRow {
    fn current(&self) -> bool {
        self.result.is_current(&self.key)
    }
}
struct Host {
    snapshot: LyricMatchSnapshot,
    editor: WeakEntity<TrackEditorDialog>,
    editor_generation: u64,
    track_id: i64,
    track_path: String,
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
        self.editor.upgrade().is_some_and(|e| {
            let s = e.read(cx).session();
            s.is_open()
                && !s.is_saving()
                && s.session_generation() == self.editor_generation
                && s.draft()
                    .is_some_and(|d| d.matches_identity(self.track_id, &self.track_path))
        })
    }
    fn matches(&self, generation: LyricMatchGeneration, cx: &App) -> bool {
        self.snapshot.open && generation == self.snapshot.generation && self.current(cx)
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
fn verified_row(
    item: &CatalogItem,
    key: AuthorizedLxTrack,
    result: ResolvedLxLyrics,
    score: u8,
    zh: bool,
) -> Option<VerifiedRow> {
    if !result.is_current(&key) {
        return None;
    }
    let safe_text = |s: &str| {
        !s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    };
    if !safe_text(&result.lyrics.lyric)
        || [
            &result.lyrics.translation,
            &result.lyrics.romanization,
            &result.lyrics.word_timing,
        ]
        .into_iter()
        .flatten()
        .any(|text| !safe_text(text))
    {
        return None;
    }
    let (lines, mut features) = preview_lines(&result.lyrics);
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
    let raw = pack(&result.lyrics);
    // Original editor accepts at most its own bounded input; never truncate a
    // timed bundle (which would corrupt base64 and timing).
    if raw.len() > 1024 * 1024 {
        return None;
    }
    let candidate = LyricCandidate {
        key: format!("{}:{}", item.provider.id(), item.id),
        lyric_source: item.provider.id().into(),
        title: sanitize_single_line(&item.title, MAX_TEXT_CHARS),
        artist: sanitize_single_line(&item.artist, MAX_TEXT_CHARS),
        album: sanitize_single_line(&item.album, MAX_TEXT_CHARS),
        duration: item
            .duration_ms
            .map(super::track_editor::model::format_duration_ms)
            .unwrap_or_default(),
        creator: String::new(),
        score,
        source_label: provider_name(item.provider, zh),
        features,
        community_source_url: None,
    };
    Some(VerifiedRow {
        key,
        result,
        candidate,
        lines,
        raw,
    })
}

enum SearchUpdate {
    Unavailable(CatalogProvider),
    Failed(CatalogProvider),
    Row(CatalogProvider, VerifiedRow),
    Done(CatalogProvider),
}
async fn search_provider(
    provider: CatalogProvider,
    query: String,
    seed: Seed,
    query_from_filename: bool,
    zh: bool,
    tx: tokio::sync::mpsc::UnboundedSender<SearchUpdate>,
) {
    let Some(selection) = selection_for_lyrics(provider) else {
        let _ = tx.send(SearchUpdate::Unavailable(provider));
        return;
    };
    let Ok(page) = catalog_search::search(provider, CatalogCategory::Songs, &query, 1).await else {
        let _ = tx.send(SearchUpdate::Failed(provider));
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
    // Do not ask the source to resolve every page item. The top candidates
    // still require actual usable lyric text and current authorization.
    for (score, item) in ranked.into_iter().take(MAX_MATCHES_PER_PROVIDER) {
        if tx.is_closed() {
            return;
        }
        let Ok(key) =
            AuthorizedLxTrack::from_catalog(selection.clone(), &item, LxQuality::Lossless)
        else {
            continue;
        };
        let store = meliora_core::source_store::profile_store();
        let Ok(result) = key.resolve_lyrics(&store, &item).await else {
            continue;
        };
        if let Some(row) = verified_row(&item, key, result, score, zh) {
            if tx.send(SearchUpdate::Row(provider, row)).is_err() {
                return;
            }
        }
    }
    let _ = tx.send(SearchUpdate::Done(provider));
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
            state.done = !matches!(state.id.as_str(), "kw" | "wy");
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
        let a = search_provider(
            IMPLEMENTED[0],
            query.clone(),
            seed.clone(),
            from_filename,
            zh,
            tx.clone(),
        );
        let b = search_provider(IMPLEMENTED[1], query, seed, from_filename, zh, tx);
        tokio::join!(a, b);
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
                        SearchUpdate::Unavailable(p)=>{
                            let status=h.msg("未授权或未重新连接","Not authorized or reconnected");
                            h.set_source(p.id(),0,status,String::new());
                        }
                        SearchUpdate::Failed(p)=>{
                            let status=h.msg("目录请求失败","Catalog request failed");
                            h.set_source(p.id(),0,status,String::new());
                        }
                        SearchUpdate::Row(p,row)=>{
                            if !row.current(){return;}
                            h.snapshot.candidates.push(row.candidate.clone());
                            h.snapshot.candidates.sort_by_key(|c|std::cmp::Reverse(c.score));
                            h.rows.insert(row.candidate.key.clone(),row);
                            let count=h.snapshot.candidates.iter().filter(|r|r.lyric_source==p.id()).count();
                            if let Some(s)=h.snapshot.sources.iter_mut().find(|s|s.id==p.id()){s.count=count;}
                        }
                        SearchUpdate::Done(p)=>{
                            let count=h.snapshot.candidates.iter().filter(|r|r.lyric_source==p.id()).count();
                            let status=h.msg("完成","Done");h.set_source(p.id(),count,status,String::new());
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
                if h.rows.is_empty(){h.snapshot.error=Some(h.msg("没有可用歌词；请检查设置中的已授权音源，或调整关键词","No usable lyrics. Check the authorized source in Settings or adjust the query."));}}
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
            let (editor, id, path, session, raw) = {
                let s = h.borrow();
                if !into_editor
                    || !s.matches(generation, cx)
                    || s.snapshot.preview.generation != preview_generation
                    || s.snapshot.preview.candidate_key.as_deref() != Some(&key)
                {
                    return;
                }
                let Some(row) = s.rows.get(&key).filter(|r| r.current()) else {
                    return;
                };
                let Some(editor) = s.editor.upgrade() else {
                    return;
                };
                (
                    editor,
                    s.track_id,
                    s.track_path.clone(),
                    s.editor_generation,
                    row.raw.clone(),
                )
            };
            if editor.update(cx, |e, cx| {
                e.apply_lyrics_match(id, &path, session, raw, cx)
            }) {
                dismiss(d, h, cx);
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
    let clean = |v: &str| {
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
    };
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
    let seed = LyricMatchSeed {
        title: title.clone(),
        artist: artist.clone(),
        query: query.clone(),
        query_from_filename,
    };
    let bg = cx.global::<Theme>().background_primary;
    let dark = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5;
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
        into_editor: true,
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
        editor: editor.downgrade(),
        editor_generation: session,
        track_id: draft.track_id,
        track_path: draft.track_path,
        seed: Seed {
            title,
            artist,
            album: clean(&draft.fields.album),
            duration_ms: Some(duration_ms),
        },
        rows: HashMap::new(),
        epoch: 0,
        preview_epoch: 0,
        search_abort: None,
    }));
    let return_focus = editor.read(cx).lyric_return_focus(cx);
    let dialog = cx.new(|cx| {
        let mut d = ListenFreeLyricsMatchDialog::new(Arc::new(snapshot), cx);
        d.set_return_focus(Some(return_focus));
        let release = state.clone();
        cx.on_release(move |_, _| {
            let mut h = release.borrow_mut();
            h.cancel();
            h.rows.clear();
            h.snapshot.open = false;
        })
        .detach();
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
