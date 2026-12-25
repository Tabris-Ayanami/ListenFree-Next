//! Pure `std` controlled state model, capability gates, sanitization,
//! localization, and typed event contract for ListenFree's original
//! `LyricsMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/LyricsMatchPopup.qml`: lines 1-227
//! - `music_player_desktop/translations/en_US.{json,tsv}`
//! - `src/qmlbridge/lyric_matching.cpp`: lines 146-201
//! - `tests/qml/tst_lyric_search.qml` & `tests/qml/tst_lyric_match_preview.qml`
//!
//! Security & ownership guarantees:
//! - Default [`LyricMatchCapabilities`] is strictly fail-closed (all `false`).
//! - Zero network, filesystem, clipboard, account, raw-lyrics persistence, or
//!   external URL launching inside this module.
//! - Every snapshot and event carries explicit monotonic [`LyricMatchGeneration`]
//!   and preview updates carry monotonic [`LyricPreviewGeneration`]. Stale
//!   snapshots, stale previews, mismatched candidate keys, and empty payloads
//!   never overwrite newer state or enable Apply.
//! - Community URLs are only checked for basic safe displayability (`http://` /
//!   `https://`, non-empty host, no whitespace/control chars). The emitted
//!   [`LyricMatchEvent::OpenCommunityOriginal`] contains only `{ key, generation }`
//!   so Dot's backend looks up and validates the URL authoritatively on explicit click.
//! - Zero GPUI dependencies so model logic compiles and tests standalone with
//!   `rustc --edition=2024 --test -D warnings`.

#![allow(dead_code)]

use std::collections::HashSet;

use super::layout::DEFAULT_OVERLAY_CORNER_RADIUS;

pub const MAX_QUERY_CHARS: usize = 256;
pub const MAX_TEXT_CHARS: usize = 512;
pub const MAX_ERROR_CHARS: usize = 512;
pub const MAX_LYRIC_LINE_CHARS: usize = 2048;
pub const MAX_URL_CHARS: usize = 2048;
pub const MAX_BADGE_CHARS: usize = 64;
pub const MAX_SOURCE_ID_CHARS: usize = 64;
pub const MAX_KEY_CHARS: usize = 256;

/// Monotonic host session/search generation. Incremented whenever the popup
/// opens for a track, switches tracks, or starts a new host session.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct LyricMatchGeneration(pub u64);

/// Monotonic preview generation within a host session (`0` means no preview).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct LyricPreviewGeneration(pub u64);

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum LyricMatchTheme {
    #[default]
    Light,
    Dark,
}

impl LyricMatchTheme {
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum LyricMatchLocale {
    #[default]
    ZhCn,
    EnUs,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum LyricMatchMotionStyle {
    #[default]
    Elegant,
    Bright,
}

impl LyricMatchMotionStyle {
    /// `AppTheme.qml:82`: `motionStyle === "Bright" ? 0.72 : 1.0`.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Elegant => 1.0,
            Self::Bright => 0.72,
        }
    }
}

/// Exact localized strings matching `LyricsMatchPopup.qml` and `en_US.{json,tsv}`.
///
/// Note on subtitle & empty-source copy: `en_US.json` still holds an older
/// subtitle string and omits the two-line empty-source text, so their English
/// entries below faithfully translate the pinned `LyricsMatchPopup.qml` lines
/// 55 and 150.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LyricMatchCopy {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub close_tooltip: &'static str,
    pub query_placeholder: &'static str,
    pub search_label: &'static str,
    pub stop_label: &'static str,
    pub all_sources_label: &'static str,
    pub results_header: &'static str,
    pub searching_empty: &'static str,
    pub source_empty: &'static str,
    pub preview_title_fallback: &'static str,
    pub preview_subtitle_fallback: &'static str,
    pub preview_empty: &'static str,
    pub community_original_label: &'static str,
    pub cancel_label: &'static str,
    pub use_for_editor_label: &'static str,
    pub apply_and_save_label: &'static str,
    pub word_timing_label: &'static str,
    pub capability_disabled_tooltip: &'static str,
}

impl LyricMatchLocale {
    pub const fn copy(self) -> LyricMatchCopy {
        match self {
            Self::ZhCn => LyricMatchCopy {
                title: "歌词匹配",
                subtitle: "多来源歌词与社区 TTML · 结果陆续显示，可随时预览和使用",
                close_tooltip: "关闭",
                query_placeholder: "歌曲标题 / 艺术家",
                search_label: "搜索",
                stop_label: "停止",
                all_sources_label: "全部",
                results_header: "匹配结果",
                searching_empty: "正在搜索并验证歌词…",
                source_empty: "此来源暂无可用歌词\n可切换来源或调整关键词",
                preview_title_fallback: "歌词预览",
                preview_subtitle_fallback: "选择左侧结果，查看原文与译文",
                preview_empty: "选择候选，预览歌词",
                community_original_label: "查看社区原稿",
                cancel_label: "取消",
                use_for_editor_label: "使用此歌词",
                apply_and_save_label: "应用并保存",
                word_timing_label: "逐字",
                capability_disabled_tooltip: "当前能力未授权或不可用",
            },
            Self::EnUs => LyricMatchCopy {
                title: "Find lyrics",
                subtitle: "Multiple lyric sources & community TTML · Results appear as they arrive; preview or apply anytime",
                close_tooltip: "Close",
                query_placeholder: "Track title / Artist",
                search_label: "Search",
                stop_label: "Stop",
                all_sources_label: "All",
                results_header: "Matches",
                searching_empty: "Finding and verifying lyrics…",
                source_empty: "No usable lyrics from this source\nTry another source or refine the keywords",
                preview_title_fallback: "Lyric preview",
                preview_subtitle_fallback: "Select a result on the left to view lyrics and translations",
                preview_empty: "Select a match to preview lyrics",
                community_original_label: "View community source",
                cancel_label: "Cancel",
                use_for_editor_label: "Use these lyrics",
                apply_and_save_label: "Apply and save",
                word_timing_label: "Word timing",
                capability_disabled_tooltip: "Unavailable until authorized by host",
            },
        }
    }
}

/// Host capability flags. Defaults to all disabled (fail-closed) so no action
/// fires or fakes success until Dot's backend explicitly authorizes it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricMatchCapabilities {
    pub search: bool,
    pub stop: bool,
    pub preview: bool,
    pub apply: bool,
    pub open_community_original: bool,
}

impl LyricMatchCapabilities {
    pub const fn all_disabled() -> Self {
        Self {
            search: false,
            stop: false,
            preview: false,
            apply: false,
            open_community_original: false,
        }
    }
}

/// Track seed supplied when opening the matcher (`lyricMatchSeed` semantics).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricMatchSeed {
    pub title: String,
    pub artist: String,
    pub query: String,
    pub query_from_filename: bool,
}

impl LyricMatchSeed {
    /// Exact `LyricsMatchPopup.qml:26` + `lyric_matching.cpp:166` fallback.
    pub fn default_query(&self) -> String {
        let q = sanitize_single_line(&self.query, MAX_QUERY_CHARS);
        if !q.is_empty() {
            return q;
        }
        join_non_empty(
            &[
                sanitize_single_line(&self.title, MAX_QUERY_CHARS),
                sanitize_single_line(&self.artist, MAX_QUERY_CHARS),
            ],
            " ",
        )
    }
}

/// Per-source progress status displayed in the horizontal source filter tabs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricSourceStatus {
    pub id: String,
    pub label: String,
    pub count: usize,
    pub done: bool,
    pub state: String,
    pub detail: String,
}

impl LyricSourceStatus {
    /// Exact `LyricsMatchPopup.qml:92` label formula.
    pub fn tab_text(&self) -> String {
        if self.count > 0 {
            format!("{} {}", self.label, self.count)
        } else if self.done {
            self.label.clone()
        } else {
            format!("{} ···", self.label)
        }
    }

    /// Exact `LyricsMatchPopup.qml:97-98` tooltip text (`None` for `"all"` or empty).
    pub fn tooltip_text(&self) -> Option<String> {
        if self.id == "all" {
            return None;
        }
        let joined = join_non_empty(
            &[
                sanitize_single_line(&self.state, MAX_TEXT_CHARS),
                sanitize_single_line(&self.detail, MAX_TEXT_CHARS),
            ],
            " · ",
        );
        (!joined.is_empty()).then_some(joined)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateBadge {
    pub label: String,
    pub is_word_timing: bool,
}

/// Candidate lyric match entry keyed by stable `key` (never list index).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricCandidate {
    pub key: String,
    pub lyric_source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: String,
    pub creator: String,
    pub score: u8,
    pub source_label: String,
    pub features: Vec<String>,
    /// Optional community source URL supplied by host. Display-checked only;
    /// UI never opens URLs directly.
    pub community_source_url: Option<String>,
}

impl LyricCandidate {
    /// Exact `LyricsMatchPopup.qml:132`: `[artist, album].filter(Boolean).join(" · ")`.
    pub fn meta_line(&self) -> String {
        join_non_empty(&[self.artist.clone(), self.album.clone()], " · ")
    }

    /// Exact `LyricsMatchPopup.qml:133`: `[duration, creator].filter(Boolean).join(" · ")`.
    pub fn submeta_line(&self) -> String {
        join_non_empty(&[self.duration.clone(), self.creator.clone()], " · ")
    }

    /// Exact `LyricsMatchPopup.qml:137-141` badge list (omitting blank strings).
    /// Never fabricates a word-timing badge; only highlights host-provided tags.
    pub fn badges(&self) -> Vec<CandidateBadge> {
        let mut out = Vec::new();
        if !self.source_label.is_empty() {
            out.push(CandidateBadge {
                is_word_timing: is_word_timing_badge(&self.source_label),
                label: self.source_label.clone(),
            });
        }
        for feat in &self.features {
            if !feat.is_empty() {
                out.push(CandidateBadge {
                    is_word_timing: is_word_timing_badge(feat),
                    label: feat.clone(),
                });
            }
        }
        out
    }

    /// Returns `true` only when the candidate carries a syntactically safe
    /// `http://` or `https://` community source URL.
    pub fn has_safe_community_url(&self) -> bool {
        self.community_source_url
            .as_deref()
            .is_some_and(is_safe_community_url)
    }
}

/// Preview line following the existing LRC semantics (`time_ms` may be absent;
/// word-by-word timing is intentionally not fabricated here).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricPreviewLine {
    pub time_ms: Option<u64>,
    pub text: String,
    pub translation: Option<String>,
    pub romanization: Option<String>,
}

impl LyricPreviewLine {
    pub fn formatted_time(&self) -> String {
        format_lyric_time(self.time_ms)
    }

    /// Exact `LyricsMatchPopup.qml:196`: `line.modelData.text || "♪"`.
    pub fn display_text(&self) -> &str {
        if self.text.is_empty() {
            "♪"
        } else {
            &self.text
        }
    }
}

/// Controlled lyric preview payload bound to `(preview_generation, candidate_key)`.
/// Raw unparsed lyrics text is intentionally NOT stored in UI state; the host
/// indicates applicability via `has_applicable_lyrics` and resolves the payload
/// authoritatively on `Accept`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricMatchPreview {
    pub generation: LyricPreviewGeneration,
    pub candidate_key: Option<String>,
    pub has_applicable_lyrics: bool,
    pub lines: Vec<LyricPreviewLine>,
}

impl LyricMatchPreview {
    /// Helper matching `LyricsMatchPopup.qml:218` (`lyricPreview.trim().length > 0`).
    pub fn has_non_empty_lyrics(raw: &str) -> bool {
        !raw.trim().is_empty()
    }
}

/// Immutable host snapshot passed to [`LyricMatchModel::sync_snapshot`].
#[derive(Clone, Debug, PartialEq)]
pub struct LyricMatchSnapshot {
    pub open: bool,
    pub generation: LyricMatchGeneration,
    pub seed: LyricMatchSeed,
    pub into_editor: bool,
    pub busy: bool,
    pub sources: Vec<LyricSourceStatus>,
    pub candidates: Vec<LyricCandidate>,
    pub preview: LyricMatchPreview,
    pub error: Option<String>,
    pub capabilities: LyricMatchCapabilities,
    pub theme: LyricMatchTheme,
    pub locale: LyricMatchLocale,
    pub motion_enabled: bool,
    pub motion_style: LyricMatchMotionStyle,
    pub overlay_corner_radius: f32,
}

impl Default for LyricMatchSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            generation: LyricMatchGeneration(0),
            seed: LyricMatchSeed::default(),
            into_editor: false,
            busy: false,
            sources: Vec::new(),
            candidates: Vec::new(),
            preview: LyricMatchPreview::default(),
            error: None,
            capabilities: LyricMatchCapabilities::all_disabled(),
            theme: LyricMatchTheme::default(),
            locale: LyricMatchLocale::default(),
            motion_enabled: true,
            motion_style: LyricMatchMotionStyle::default(),
            overlay_corner_radius: DEFAULT_OVERLAY_CORNER_RADIUS,
        }
    }
}

/// Typed events emitted by the controlled UI. The UI never performs side effects directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LyricMatchEvent {
    Search {
        query: String,
        generation: LyricMatchGeneration,
    },
    Stop {
        generation: LyricMatchGeneration,
    },
    Preview {
        candidate_key: String,
        generation: LyricMatchGeneration,
    },
    Accept {
        key: String,
        preview_generation: LyricPreviewGeneration,
        generation: LyricMatchGeneration,
        into_editor: bool,
    },
    OpenCommunityOriginal {
        key: String,
        generation: LyricMatchGeneration,
    },
    Dismiss {
        generation: LyricMatchGeneration,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SourceFilter {
    #[default]
    All,
    Source(String),
}

impl SourceFilter {
    pub fn id(&self) -> &str {
        match self {
            Self::All => "all",
            Self::Source(id) => id.as_str(),
        }
    }

    pub fn from_id(id: &str) -> Self {
        if id.is_empty() || id == "all" {
            Self::All
        } else {
            Self::Source(id.to_string())
        }
    }
}

/// Side-effect instructions returned from [`LyricMatchModel::sync_snapshot`] so
/// the GPUI shell stays synchronized without re-entrant mutation or redundant resets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncEffects {
    pub accepted: bool,
    pub generation_changed: bool,
    pub opened: bool,
    pub closed: bool,
    pub query_sync: Option<String>,
    pub reset_candidate_scroll: bool,
    pub reset_preview_scroll: bool,
    pub candidates_changed: bool,
    pub preview_changed: bool,
    pub stale_preview_ignored: bool,
}

/// Pure-std controlled state machine backing `ListenFreeLyricsMatchDialog`.
#[derive(Clone, Debug)]
pub struct LyricMatchModel {
    snapshot: LyricMatchSnapshot,
    query_draft: String,
    source_filter: SourceFilter,
    selected_key: Option<String>,
    /// Minimum preview generation required before a preview is accepted for the
    /// active selection (bumped locally on `Search` so a pre-search preview with
    /// the same candidate key cannot masquerade as a fresh post-search match).
    preview_generation_floor: LyricPreviewGeneration,
    dismiss_pending_for: Option<LyricMatchGeneration>,
    accept_pending_for: Option<(LyricMatchGeneration, LyricPreviewGeneration, String)>,
    pending_open_focus: bool,
    pending_return_focus: bool,
    /// Inert data kept only while exit fade-out runs (`tst_lyric_match_preview.qml:95-103`).
    exit_visual: Option<RetainedExitVisual>,
}

/// Read-only visual state rendered while the popup fades out (`!is_open`).
/// Dropped as soon as exit settles (`release_exit_visual`).
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedExitVisual {
    pub snapshot: LyricMatchSnapshot,
    pub query_display: String,
    pub source_filter: SourceFilter,
    pub selected_key: Option<String>,
    pub preview_lines: Vec<LyricPreviewLine>,
}

impl LyricMatchModel {
    pub fn new(initial: LyricMatchSnapshot) -> Self {
        let sanitized = sanitize_snapshot(initial);
        let initial_open = sanitized.open;
        let query_draft = if initial_open {
            sanitized.seed.default_query()
        } else {
            String::new()
        };
        Self {
            snapshot: sanitized,
            query_draft,
            source_filter: SourceFilter::All,
            selected_key: None,
            preview_generation_floor: LyricPreviewGeneration(0),
            dismiss_pending_for: None,
            accept_pending_for: None,
            pending_open_focus: initial_open,
            pending_return_focus: false,
            exit_visual: None,
        }
    }

    pub fn snapshot(&self) -> &LyricMatchSnapshot {
        &self.snapshot
    }

    pub fn generation(&self) -> LyricMatchGeneration {
        self.snapshot.generation
    }

    pub fn is_open(&self) -> bool {
        self.snapshot.open
    }

    pub fn query_draft(&self) -> &str {
        &self.query_draft
    }

    pub fn source_filter(&self) -> &SourceFilter {
        &self.source_filter
    }

    pub fn selected_key(&self) -> Option<&str> {
        self.selected_key.as_deref()
    }

    pub fn exit_visual(&self) -> Option<&RetainedExitVisual> {
        self.exit_visual.as_ref()
    }

    pub fn release_exit_visual(&mut self) {
        self.exit_visual = None;
    }

    pub fn take_pending_open_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_open_focus)
    }

    pub fn take_pending_return_focus(&mut self) -> bool {
        std::mem::take(&mut self.pending_return_focus)
    }

    /// Synchronizes an immutable host snapshot.
    ///
    /// Rules:
    /// - `incoming.generation < self.snapshot.generation`: strictly rejected.
    /// - `incoming.generation > self.snapshot.generation`: session reset (`selected_key`,
    ///   `source_filter`, `query_draft`, `preview_generation_floor`, scroll resets).
    /// - `incoming.generation == self.snapshot.generation`:
    ///   - Stale `preview.generation < self.snapshot.preview.generation` is ignored
    ///     without rolling back newer preview lines.
    ///   - Reordering `candidates` preserves `selected_key` and preview scroll!
    ///   - `open: true -> false` captures inert `exit_visual`, clears active
    ///     selection/filter/query/preview immediately, and requests return focus.
    pub fn sync_snapshot(&mut self, incoming: LyricMatchSnapshot) -> SyncEffects {
        let mut fx = SyncEffects::default();
        if incoming.generation < self.snapshot.generation {
            return fx;
        }

        let mut next = sanitize_snapshot(incoming);
        let was_open = self.snapshot.open;
        let gen_changed = next.generation > self.snapshot.generation;
        fx.accepted = true;
        fx.generation_changed = gen_changed;

        if was_open && !next.open {
            // Preserve the current visual frame only while exit opacity fades out.
            let lines = self.preview_lines().to_vec();
            self.exit_visual = Some(RetainedExitVisual {
                snapshot: self.snapshot.clone(),
                query_display: self.query_draft.clone(),
                source_filter: self.source_filter.clone(),
                selected_key: self.selected_key.clone(),
                preview_lines: lines,
            });
            self.snapshot = LyricMatchSnapshot {
                open: false,
                generation: next.generation,
                theme: next.theme,
                locale: next.locale,
                motion_enabled: next.motion_enabled,
                motion_style: next.motion_style,
                overlay_corner_radius: next.overlay_corner_radius,
                capabilities: LyricMatchCapabilities::all_disabled(),
                ..LyricMatchSnapshot::default()
            };
            self.query_draft.clear();
            self.source_filter = SourceFilter::All;
            self.selected_key = None;
            self.preview_generation_floor = LyricPreviewGeneration(0);
            self.dismiss_pending_for = None;
            self.accept_pending_for = None;
            self.pending_open_focus = false;
            self.pending_return_focus = true;
            fx.closed = true;
            fx.query_sync = Some(String::new());
            fx.reset_candidate_scroll = true;
            fx.reset_preview_scroll = true;
            fx.candidates_changed = true;
            fx.preview_changed = true;
            return fx;
        }

        if next.open {
            // Quick reopen during fade-out cancels the inert visual capture cleanly.
            self.exit_visual = None;
        }

        if !was_open && next.open {
            fx.opened = true;
            self.pending_open_focus = true;
            self.pending_return_focus = false;
            self.dismiss_pending_for = None;
            self.accept_pending_for = None;
            self.source_filter = SourceFilter::All;
            self.selected_key = None;
            self.preview_generation_floor = LyricPreviewGeneration(0);
            let q = next.seed.default_query();
            self.query_draft = q.clone();
            fx.query_sync = Some(q);
            fx.reset_candidate_scroll = true;
            fx.reset_preview_scroll = true;
            fx.candidates_changed = true;
            fx.preview_changed = true;
            self.snapshot = next;
            return fx;
        }

        if !next.open {
            // Closed -> closed update (theme/locale/generation bump only).
            self.snapshot = next;
            return fx;
        }

        if gen_changed {
            self.dismiss_pending_for = None;
            self.accept_pending_for = None;
            self.source_filter = SourceFilter::All;
            self.selected_key = None;
            self.preview_generation_floor = LyricPreviewGeneration(0);
            let q = next.seed.default_query();
            self.query_draft = q.clone();
            fx.query_sync = Some(q);
            fx.reset_candidate_scroll = true;
            fx.reset_preview_scroll = true;
            fx.candidates_changed = true;
            fx.preview_changed = true;
            self.snapshot = next;
            return fx;
        }

        // Same open generation: unlock pending flags so host rejection/updates remain actionable.
        if self.dismiss_pending_for == Some(next.generation) {
            self.dismiss_pending_for = None;
        }
        if let Some((g, pg, _)) = self.accept_pending_for.as_ref()
            && (*g != next.generation || *pg != next.preview.generation || next.error.is_some())
        {
            self.accept_pending_for = None;
        }

        fx.candidates_changed = self.snapshot.candidates != next.candidates;

        // Protect preview against out-of-order stale preview generations.
        if next.preview.generation < self.snapshot.preview.generation {
            fx.stale_preview_ignored = true;
            next.preview = self.snapshot.preview.clone();
        } else {
            let preview_identity_changed = self.snapshot.preview.generation
                != next.preview.generation
                || self.snapshot.preview.candidate_key != next.preview.candidate_key
                || self.snapshot.preview.lines != next.preview.lines
                || self.snapshot.preview.has_applicable_lyrics
                    != next.preview.has_applicable_lyrics;
            if preview_identity_changed {
                fx.preview_changed = true;
                fx.reset_preview_scroll = true;
            }
        }

        // Keep `source_filter` pointing at `"all"` if a host drops that source tab?
        // Only if the source disappeared AND there are no candidates left for it;
        // keeping the user's explicit filter matches `LyricsMatchPopup.qml` so they
        // see "此来源暂无可用歌词" instead of jumping unexpectedly.
        self.snapshot = next;
        fx
    }

    pub fn set_query_draft(&mut self, value: &str) -> String {
        let cleaned = sanitize_query_input(value, MAX_QUERY_CHARS);
        self.query_draft = cleaned.clone();
        cleaned
    }

    /// Sets the active source tab filter locally (never triggers a host search).
    /// Returns `true` when the candidate list should scroll back to top.
    pub fn set_source_filter(&mut self, filter: SourceFilter) -> bool {
        let normalized = match filter {
            SourceFilter::All => SourceFilter::All,
            SourceFilter::Source(id) => {
                let cleaned = sanitize_single_line(&id, MAX_SOURCE_ID_CHARS);
                if cleaned.is_empty() || cleaned == "all" {
                    SourceFilter::All
                } else {
                    SourceFilter::Source(cleaned)
                }
            }
        };
        let changed = self.source_filter != normalized;
        self.source_filter = normalized;
        changed || true // QML always sets `candidates.contentY = 0` on tab tap.
    }

    /// Resolves query text for Search, mirroring `lyric_matching.cpp:170-171`.
    pub fn effective_search_query(&self) -> String {
        let trimmed = self.query_draft.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.snapshot.seed.default_query()
        }
    }

    /// Synthesizes `[All, ...sources]` matching `LyricsMatchPopup.qml:17`.
    pub fn source_tabs(&self) -> Vec<LyricSourceStatus> {
        let copy = self.snapshot.locale.copy();
        let mut tabs = Vec::with_capacity(self.snapshot.sources.len() + 1);
        tabs.push(LyricSourceStatus {
            id: "all".to_string(),
            label: copy.all_sources_label.to_string(),
            count: self.snapshot.candidates.len(),
            done: true,
            state: String::new(),
            detail: String::new(),
        });
        for src in &self.snapshot.sources {
            if src.id == "all" || src.id.is_empty() {
                continue;
            }
            tabs.push(src.clone());
        }
        tabs
    }

    /// Exact `LyricsMatchPopup.qml:14`.
    pub fn visible_candidates(&self) -> Vec<&LyricCandidate> {
        match &self.source_filter {
            SourceFilter::All => self.snapshot.candidates.iter().collect(),
            SourceFilter::Source(id) => self
                .snapshot
                .candidates
                .iter()
                .filter(|row| row.lyric_source == *id)
                .collect(),
        }
    }

    /// Exact `LyricsMatchPopup.qml:15`: index in full `candidates`, NOT `visibleResults`.
    pub fn selected_index(&self) -> Option<usize> {
        let key = self.selected_key.as_deref()?;
        self.snapshot
            .candidates
            .iter()
            .position(|row| row.key == key)
    }

    /// Exact `LyricsMatchPopup.qml:16`.
    pub fn selected_candidate(&self) -> Option<&LyricCandidate> {
        self.selected_index()
            .and_then(|idx| self.snapshot.candidates.get(idx))
    }

    /// Returns the active preview ONLY when it belongs to the currently selected
    /// candidate, has a valid non-zero generation at or above the local floor,
    /// and that candidate still exists in the current candidate list.
    pub fn active_preview(&self) -> Option<&LyricMatchPreview> {
        if !self.snapshot.open {
            return None;
        }
        let selected_key = self.selected_key.as_deref()?;
        let _ = self.selected_candidate()?;
        let preview = &self.snapshot.preview;
        if preview.generation.0 == 0 || preview.generation < self.preview_generation_floor {
            return None;
        }
        if preview.candidate_key.as_deref() != Some(selected_key) {
            return None;
        }
        Some(preview)
    }

    /// Lines to display in the preview pane (empty if preview doesn't match selection).
    pub fn preview_lines(&self) -> &[LyricPreviewLine] {
        self.active_preview()
            .map(|p| p.lines.as_slice())
            .unwrap_or(&[])
    }

    pub fn can_search(&self) -> bool {
        self.snapshot.open
            && self.snapshot.capabilities.search
            && !self.effective_search_query().is_empty()
    }

    pub fn can_stop(&self) -> bool {
        self.snapshot.open && self.snapshot.busy && self.snapshot.capabilities.stop
    }

    pub fn can_preview(&self) -> bool {
        self.snapshot.open && self.snapshot.capabilities.preview
    }

    /// Fail-closed Apply check:
    /// requires open popup, authorized `apply` capability, selected candidate
    /// still present, matching `preview.candidate_key` and non-zero fresh
    /// `preview.generation`, and `preview.has_applicable_lyrics`.
    pub fn can_apply(&self) -> bool {
        self.snapshot.open
            && self.snapshot.capabilities.apply
            && self
                .active_preview()
                .is_some_and(|p| p.has_applicable_lyrics)
    }

    pub fn community_original_visible(&self) -> bool {
        self.selected_candidate()
            .is_some_and(LyricCandidate::has_safe_community_url)
    }

    pub fn can_open_community_original(&self) -> bool {
        self.snapshot.open
            && self.snapshot.capabilities.open_community_original
            && self.community_original_visible()
    }

    pub fn submit_search(
        &mut self,
        expected_generation: LyricMatchGeneration,
    ) -> Option<LyricMatchEvent> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        if !self.can_search() {
            return None;
        }
        let query = self.effective_search_query();
        if query.is_empty() {
            return None;
        }
        // Exact QML behavior: starting a search clears selected key and invalidates
        // any pre-search preview until the host supplies a newer preview generation.
        self.selected_key = None;
        self.accept_pending_for = None;
        self.preview_generation_floor = LyricPreviewGeneration(
            self.snapshot
                .preview
                .generation
                .0
                .max(self.preview_generation_floor.0)
                .saturating_add(1),
        );
        Some(LyricMatchEvent::Search {
            query,
            generation: self.snapshot.generation,
        })
    }

    /// Emits `Stop { generation }` WITHOUT clearing `selected_key` or the
    /// verified preview (`tst_lyric_search.qml:41-46`).
    pub fn request_stop(
        &self,
        expected_generation: LyricMatchGeneration,
    ) -> Option<LyricMatchEvent> {
        if self.snapshot.generation != expected_generation || !self.can_stop() {
            return None;
        }
        Some(LyricMatchEvent::Stop {
            generation: self.snapshot.generation,
        })
    }

    pub fn select_candidate(
        &mut self,
        key: &str,
        expected_generation: LyricMatchGeneration,
    ) -> Option<LyricMatchEvent> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        if !self.snapshot.capabilities.preview {
            return None;
        }
        if key.is_empty() || !self.snapshot.candidates.iter().any(|c| c.key == key) {
            return None;
        }
        self.selected_key = Some(key.to_string());
        self.accept_pending_for = None;
        Some(LyricMatchEvent::Preview {
            candidate_key: key.to_string(),
            generation: self.snapshot.generation,
        })
    }

    pub fn request_apply(
        &mut self,
        expected_generation: LyricMatchGeneration,
        expected_preview_generation: LyricPreviewGeneration,
        expected_key: &str,
    ) -> Option<LyricMatchEvent> {
        if !self.can_apply() || self.snapshot.generation != expected_generation {
            return None;
        }
        let preview = self.active_preview()?;
        let preview_gen = preview.generation;
        if preview_gen != expected_preview_generation {
            return None;
        }
        let preview_key = preview.candidate_key.as_deref();
        let key = self.selected_key.as_deref()?;
        if key != expected_key || preview_key != Some(expected_key) {
            return None;
        }
        let snap_gen = self.snapshot.generation;
        let into_editor = self.snapshot.into_editor;
        let key_owned = key.to_string();
        let token = (snap_gen, preview_gen, key_owned.clone());
        if self.accept_pending_for.as_ref() == Some(&token) {
            return None;
        }
        self.accept_pending_for = Some(token);
        Some(LyricMatchEvent::Accept {
            key: key_owned,
            preview_generation: preview_gen,
            generation: snap_gen,
            into_editor,
        })
    }

    pub fn request_open_community_original(
        &self,
        expected_generation: LyricMatchGeneration,
        expected_key: &str,
    ) -> Option<LyricMatchEvent> {
        if self.snapshot.generation != expected_generation || !self.can_open_community_original() {
            return None;
        }
        let key = self.selected_key.as_deref()?;
        if key != expected_key {
            return None;
        }
        Some(LyricMatchEvent::OpenCommunityOriginal {
            key: key.to_string(),
            generation: self.snapshot.generation,
        })
    }

    pub fn request_dismiss(
        &mut self,
        expected_generation: LyricMatchGeneration,
    ) -> Option<LyricMatchEvent> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        if self.dismiss_pending_for == Some(expected_generation) {
            return None;
        }
        self.dismiss_pending_for = Some(expected_generation);
        Some(LyricMatchEvent::Dismiss {
            generation: self.snapshot.generation,
        })
    }

    /// Keyboard Up/Down navigation across currently visible candidate rows.
    /// Returns `(visible_index, PreviewEvent)` when selection moves.
    pub fn step_candidate_selection(
        &mut self,
        down: bool,
        expected_generation: LyricMatchGeneration,
    ) -> Option<(usize, LyricMatchEvent)> {
        if !self.snapshot.open
            || self.snapshot.generation != expected_generation
            || !self.snapshot.capabilities.preview
        {
            return None;
        }
        let visible_keys: Vec<String> = self
            .visible_candidates()
            .into_iter()
            .map(|c| c.key.clone())
            .collect();
        if visible_keys.is_empty() {
            return None;
        }
        let current_idx = self
            .selected_key
            .as_deref()
            .and_then(|k| visible_keys.iter().position(|vk| vk == k));
        let next_idx = match (current_idx, down) {
            (None, true) => 0,
            (None, false) => visible_keys.len() - 1,
            (Some(i), true) => (i + 1).min(visible_keys.len() - 1),
            (Some(i), false) => i.saturating_sub(1),
        };
        let next_key = visible_keys[next_idx].clone();
        let ev = self.select_candidate(&next_key, expected_generation)?;
        Some((next_idx, ev))
    }

    /// Keyboard Left/Right navigation across source tabs.
    pub fn step_source_filter(&mut self, right: bool) -> bool {
        let tabs = self.source_tabs();
        if tabs.len() <= 1 {
            return false;
        }
        let active = self.source_filter.id();
        let curr = tabs.iter().position(|t| t.id == active).unwrap_or(0);
        let next = if right {
            (curr + 1).min(tabs.len() - 1)
        } else {
            curr.saturating_sub(1)
        };
        if next == curr {
            return false;
        }
        self.set_source_filter(SourceFilter::from_id(&tabs[next].id))
    }
}

// ---------------------------------------------------------------------------
// Formatting, sanitization & URL safety helpers
// ---------------------------------------------------------------------------

/// Exact `LyricsMatchPopup.qml:29-33`:
/// `m:ss` without leading zero on minutes, or `""` when `time_ms` is `None`.
pub fn format_lyric_time(time_ms: Option<u64>) -> String {
    let Some(ms) = time_ms else {
        return String::new();
    };
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn is_word_timing_badge(label: &str) -> bool {
    matches!(label.trim(), "逐字" | "Word timing")
}

/// Checks only basic display safety for a community source URL.
/// Allows strictly `http://` or `https://` with a non-empty host and no ASCII
/// control characters, whitespace, or embedded userinfo (`@` before path).
/// Authoritative validation and launching remain exclusively in Dot's backend.
pub fn is_safe_community_url(raw: &str) -> bool {
    if raw.chars().any(char::is_control) {
        return false;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_URL_CHARS {
        return false;
    }
    if trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let rest = if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority.starts_with(':')
    {
        return false;
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return false;
        };
        if ipv6.is_empty() {
            return false;
        }
        if let Some(port) = tail.strip_prefix(':') {
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return false;
            }
        } else if !tail.is_empty() {
            return false;
        }
        ipv6
    } else if let Some((h, port)) = authority.rsplit_once(':') {
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        h
    } else {
        authority
    };
    !host.is_empty()
}

/// Sanitizes live editable query text without stripping trailing or repeated
/// spaces so multi-word typing in `TextInput` behaves naturally.
pub fn sanitize_query_input(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in input.chars() {
        if count >= max_chars {
            break;
        }
        if ch == '\r' || ch == '\n' || ch == '\t' {
            out.push(' ');
            count += 1;
        } else if ch.is_control() {
            continue;
        } else {
            out.push(ch);
            count += 1;
        }
    }
    out
}

pub fn sanitize_single_line(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    let mut count = 0usize;
    for ch in input.chars() {
        if count >= max_chars {
            break;
        }
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space && count + 1 < max_chars {
                out.push(' ');
                count += 1;
                prev_space = true;
            }
        } else {
            out.push(ch);
            count += 1;
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn sanitize_multiline(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut prev_cr = false;
    for ch in input.chars() {
        if count >= max_chars {
            break;
        }
        if ch == '\r' {
            out.push('\n');
            count += 1;
            prev_cr = true;
            continue;
        }
        if ch == '\n' {
            if prev_cr {
                prev_cr = false;
                continue;
            }
            out.push('\n');
            count += 1;
            continue;
        }
        prev_cr = false;
        if ch.is_control() {
            continue;
        }
        out.push(ch);
        count += 1;
    }
    out.trim().to_string()
}

fn join_non_empty(parts: &[String], sep: &str) -> String {
    let mut out = String::new();
    for part in parts {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(p);
    }
    out
}

fn sanitize_optional_text(opt: Option<String>, max_chars: usize) -> Option<String> {
    opt.and_then(|s| {
        let clean = sanitize_single_line(&s, max_chars);
        (!clean.is_empty()).then_some(clean)
    })
}

fn sanitize_snapshot(mut s: LyricMatchSnapshot) -> LyricMatchSnapshot {
    s.seed.title = sanitize_single_line(&s.seed.title, MAX_QUERY_CHARS);
    s.seed.artist = sanitize_single_line(&s.seed.artist, MAX_QUERY_CHARS);
    s.seed.query = sanitize_single_line(&s.seed.query, MAX_QUERY_CHARS);

    let mut seen_sources = HashSet::new();
    s.sources.retain_mut(|src| {
        src.id = sanitize_single_line(&src.id, MAX_SOURCE_ID_CHARS);
        src.label = sanitize_single_line(&src.label, MAX_BADGE_CHARS);
        src.state = sanitize_single_line(&src.state, MAX_TEXT_CHARS);
        src.detail = sanitize_single_line(&src.detail, MAX_TEXT_CHARS);
        if src.id.is_empty() || src.id == "all" {
            return false;
        }
        if src.label.is_empty() {
            src.label = src.id.clone();
        }
        seen_sources.insert(src.id.clone())
    });

    let mut seen_keys = HashSet::new();
    s.candidates.retain_mut(|c| {
        c.key = sanitize_single_line(&c.key, MAX_KEY_CHARS);
        c.lyric_source = sanitize_single_line(&c.lyric_source, MAX_SOURCE_ID_CHARS);
        c.title = sanitize_single_line(&c.title, MAX_TEXT_CHARS);
        c.artist = sanitize_single_line(&c.artist, MAX_TEXT_CHARS);
        c.album = sanitize_single_line(&c.album, MAX_TEXT_CHARS);
        c.duration = sanitize_single_line(&c.duration, MAX_BADGE_CHARS);
        c.creator = sanitize_single_line(&c.creator, MAX_TEXT_CHARS);
        c.source_label = sanitize_single_line(&c.source_label, MAX_BADGE_CHARS);
        c.score = c.score.min(100);
        c.features = c
            .features
            .iter()
            .map(|f| sanitize_single_line(f, MAX_BADGE_CHARS))
            .filter(|f| !f.is_empty())
            .collect();
        c.community_source_url = c
            .community_source_url
            .as_deref()
            .filter(|u| is_safe_community_url(u))
            .map(|u| u.trim().to_string());
        if c.key.is_empty() {
            return false;
        }
        seen_keys.insert(c.key.clone())
    });

    s.preview.candidate_key = sanitize_optional_text(s.preview.candidate_key, MAX_KEY_CHARS);
    for line in &mut s.preview.lines {
        line.text = sanitize_single_line(&line.text, MAX_LYRIC_LINE_CHARS);
        line.translation = sanitize_optional_text(line.translation.take(), MAX_LYRIC_LINE_CHARS);
        line.romanization = sanitize_optional_text(line.romanization.take(), MAX_LYRIC_LINE_CHARS);
    }

    s.error = s.error.and_then(|e| {
        let clean = sanitize_multiline(&e, MAX_ERROR_CHARS);
        (!clean.is_empty()).then_some(clean)
    });

    if !s.overlay_corner_radius.is_finite() || s.overlay_corner_radius < 0.0 {
        s.overlay_corner_radius = DEFAULT_OVERLAY_CORNER_RADIUS;
    }

    s
}
