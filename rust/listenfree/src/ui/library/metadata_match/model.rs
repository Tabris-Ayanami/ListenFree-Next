//! Pure `std` controlled state model, capability gates, opaque artwork token
//! validation, localization, and typed event contract for ListenFree's original
//! `MetadataMatchPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/MetadataMatchPopup.qml`: lines 1-191
//! - `music_player_desktop/pages/MusicEditorDialog.qml`: lines 25-27, 109-116, 334
//! - `music_player_desktop/AppShell.qml`: lines 82-86, 1603-1604
//! - `src/qmlbridge/lyric_matching.cpp`: lines 21-138
//! - `music_player_desktop/translations/en_US.json`
//!
//! Security & ownership guarantees:
//! - Default [`MetadataMatchCapabilities`] is strictly fail-closed (all `false`).
//! - Zero network, URL launching, filesystem I/O, saving, credentials, or raw
//!   audio/image decoding inside this module.
//! - Artwork references use strictly validated opaque [`ArtworkToken`] values
//!   (`http://`, `https://`, `file://`, `data:`, `/`, `\`, `:`, `..`, `?`, `#`,
//!   `@`, `%`, whitespace, and control characters are all rejected).
//! - Track targets use [`MetadataTarget { track_id, target_key }`] where
//!   `target_key` rejects URI schemes, slashes, backslashes, whitespace, and
//!   control characters; `seed.filename_stem` strips any directory prefix and
//!   final extension so raw absolute paths are not retained in UI state.
//! - Every snapshot and event carries monotonic [`MetadataMatchGeneration`],
//!   each open session receives a unique nonzero `session_id` captured in
//!   [`QueryInputBinding`], and every deferred event carries a one-shot
//!   [`MetadataMatchEventTicket`] re-validated immediately before dispatch.
//! - Closed generations cannot resurrect; same-generation target swaps are
//!   rejected; stale artwork previews, mismatched candidate keys, and late
//!   replies after search or candidate switching never overwrite newer state
//!   or leak into `FillSelected`.
//! - `FillSelected` expresses editor-draft fill intent ONLY and never triggers
//!   file saving.
//! - `MetadataMatchPopup.qml` has NO Stop button (`lines 62-87, 179-189`), so
//!   no synthetic Stop capability/event is added here.
//! - Zero GPUI dependencies so model logic compiles and tests standalone with
//!   `rustc --edition=2024 --test -D warnings`.

#![allow(dead_code)]

use std::collections::HashSet;

use super::layout::DEFAULT_OVERLAY_CORNER_RADIUS;

pub const MAX_QUERY_CHARS: usize = 256;
pub const MAX_TEXT_CHARS: usize = 512;
pub const MAX_ERROR_CHARS: usize = 512;
pub const MAX_KEY_CHARS: usize = 256;
pub const MAX_TARGET_KEY_CHARS: usize = 256;
pub const MAX_DURATION_CHARS: usize = 64;
pub const MAX_ARTWORK_TOKEN_CHARS: usize = 128;

/// Monotonic host session/search generation. Must strictly increase on reopen
/// or target switch.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct MetadataMatchGeneration(pub u64);

/// Monotonic artwork preview generation within a session (`0` means no preview).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct MetadataArtworkGeneration(pub u64);

/// Immutable session identity bound to a single open popup session's `TextInput`,
/// `FocusHandle`, `Subscription`, and input/focus/UI callbacks.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct QueryInputBinding {
    pub generation: MetadataMatchGeneration,
    pub session_id: u64,
}

impl QueryInputBinding {
    pub fn is_valid_for(self, model: &MetadataMatchModel) -> bool {
        self.session_id != 0 && model.matches_session(self.generation, self.session_id)
    }
}

/// One-shot ticket issued with every typed event so `window.defer` re-validates
/// state before dispatch without letting stale callbacks revoke newer tickets.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct MetadataMatchEventTicket {
    pub generation: MetadataMatchGeneration,
    pub session_id: u64,
    pub seq: u64,
}

/// Host-verified opaque artwork token. URLs, URI schemes, relative/absolute
/// paths, traversal segments, whitespace, and control characters are rejected.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ArtworkToken(String);

impl ArtworkToken {
    /// Parses an opaque artwork token containing only `[A-Za-z0-9._-]`,
    /// bounded to `1..=MAX_ARTWORK_TOKEN_CHARS`, without `..` segments.
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > MAX_ARTWORK_TOKEN_CHARS {
            return None;
        }
        if raw.contains("..") {
            return None;
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return None;
        }
        // Reject bare dot segments (".") to avoid ambiguous path-like tokens.
        if raw == "." {
            return None;
        }
        Some(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Stable identity of the editor track being matched. Uses an opaque
/// `target_key` (never a raw URL or filesystem path).
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct MetadataTarget {
    pub track_id: i64,
    pub target_key: String,
}

impl MetadataTarget {
    /// Validates and constructs a target identity. `target_key` must be
    /// non-empty, ASCII-safe or non-whitespace opaque text without URI schemes,
    /// slashes, backslashes, or control characters.
    pub fn new(track_id: i64, target_key: impl Into<String>) -> Option<Self> {
        let key = sanitize_opaque_target_key(&target_key.into())?;
        Some(Self {
            track_id,
            target_key: key,
        })
    }
}

/// Multi-source metadata search providers (MusicTag-style concurrent All + single source).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum MetadataSource {
    #[default]
    All = 0,
    NetEase = 1,
    QqMusic = 2,
    Kugou = 3,
    Kuwo = 4,
    Migu = 5,
    Itunes = 6,
}

impl MetadataSource {
    pub const ALL: [MetadataSource; 7] = [
        Self::All,
        Self::NetEase,
        Self::QqMusic,
        Self::Kugou,
        Self::Kuwo,
        Self::Migu,
        Self::Itunes,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::All),
            1 => Some(Self::NetEase),
            2 => Some(Self::QqMusic),
            3 => Some(Self::Kugou),
            4 => Some(Self::Kuwo),
            5 => Some(Self::Migu),
            6 => Some(Self::Itunes),
            _ => None,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::NetEase => "wy",
            Self::QqMusic => "tx",
            Self::Kugou => "kg",
            Self::Kuwo => "kw",
            Self::Migu => "mg",
            Self::Itunes => "itunes",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim() {
            "all" => Some(Self::All),
            "wy" => Some(Self::NetEase),
            "tx" => Some(Self::QqMusic),
            "kg" => Some(Self::Kugou),
            "kw" => Some(Self::Kuwo),
            "mg" => Some(Self::Migu),
            "itunes" => Some(Self::Itunes),
            _ => None,
        }
    }

    pub const fn label(self, copy: &MetadataMatchCopy) -> &'static str {
        match self {
            Self::All => copy.source_all,
            Self::NetEase => copy.source_netease,
            Self::QqMusic => copy.source_qq,
            Self::Kugou => copy.source_kugou,
            Self::Kuwo => copy.source_kuwo,
            Self::Migu => copy.source_migu,
            Self::Itunes => copy.source_itunes,
        }
    }

    pub const fn short_label(self, copy: &MetadataMatchCopy) -> &'static str {
        match self {
            Self::All => copy.source_all,
            Self::NetEase => copy.source_badge_wy,
            Self::QqMusic => copy.source_badge_tx,
            Self::Kugou => copy.source_badge_kg,
            Self::Kuwo => copy.source_badge_kw,
            Self::Migu => copy.source_badge_mg,
            Self::Itunes => copy.source_badge_itunes,
        }
    }
}

/// Primary + extended MusicTag selectable fields.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum MetadataField {
    Title,
    Artist,
    Album,
    Year,
    Track,
    Genre,
    AlbumArtist,
    Artwork,
}

impl MetadataField {
    pub const TEXT_FIELDS: [Self; 3] = [Self::Title, Self::Artist, Self::Album];
    pub const EXTRA_TEXT_FIELDS: [Self; 4] =
        [Self::Year, Self::Track, Self::Genre, Self::AlbumArtist];
    pub const ALL_FIELDS: [Self; 8] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::Year,
        Self::Track,
        Self::Genre,
        Self::AlbumArtist,
        Self::Artwork,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Year => "year",
            Self::Track => "track",
            Self::Genre => "genre",
            Self::AlbumArtist => "album_artist",
            Self::Artwork => "artwork",
        }
    }

    pub const fn focus_index(self) -> usize {
        match self {
            Self::Title => 0,
            Self::Artist => 1,
            Self::Album => 2,
            Self::Year => 3,
            Self::Track => 4,
            Self::Genre => 5,
            Self::AlbumArtist => 6,
            Self::Artwork => 7,
        }
    }
}

/// Boolean selection mask across primary & extended MusicTag metadata fields.
/// Defaults to all fields enabled whenever a popup opens or a candidate is selected.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct MetadataFieldFlags {
    pub title: bool,
    pub artist: bool,
    pub album: bool,
    pub year: bool,
    pub track: bool,
    pub genre: bool,
    pub album_artist: bool,
    pub artwork: bool,
}

impl Default for MetadataFieldFlags {
    fn default() -> Self {
        Self::all()
    }
}

impl MetadataFieldFlags {
    pub const fn all() -> Self {
        Self {
            title: true,
            artist: true,
            album: true,
            year: true,
            track: true,
            genre: true,
            album_artist: true,
            artwork: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            title: false,
            artist: false,
            album: false,
            year: false,
            track: false,
            genre: false,
            album_artist: false,
            artwork: false,
        }
    }

    pub const fn get(self, field: MetadataField) -> bool {
        match field {
            MetadataField::Title => self.title,
            MetadataField::Artist => self.artist,
            MetadataField::Album => self.album,
            MetadataField::Year => self.year,
            MetadataField::Track => self.track,
            MetadataField::Genre => self.genre,
            MetadataField::AlbumArtist => self.album_artist,
            MetadataField::Artwork => self.artwork,
        }
    }

    pub fn set(&mut self, field: MetadataField, checked: bool) {
        match field {
            MetadataField::Title => self.title = checked,
            MetadataField::Artist => self.artist = checked,
            MetadataField::Album => self.album = checked,
            MetadataField::Year => self.year = checked,
            MetadataField::Track => self.track = checked,
            MetadataField::Genre => self.genre = checked,
            MetadataField::AlbumArtist => self.album_artist = checked,
            MetadataField::Artwork => self.artwork = checked,
        }
    }

    pub const fn any(self) -> bool {
        self.title
            || self.artist
            || self.album
            || self.year
            || self.track
            || self.genre
            || self.album_artist
            || self.artwork
    }
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum MetadataMatchTheme {
    #[default]
    Light,
    Dark,
}

impl MetadataMatchTheme {
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum MetadataMatchLocale {
    #[default]
    ZhCn,
    EnUs,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum MetadataMatchMotionStyle {
    #[default]
    Elegant,
    Bright,
}

impl MetadataMatchMotionStyle {
    /// `AppTheme.qml:82`: `motionStyle === "Bright" ? 0.72 : 1.0`.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Elegant => 1.0,
            Self::Bright => 0.72,
        }
    }
}

/// Exact localized copy matching `MetadataMatchPopup.qml` and MusicTag extensions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MetadataMatchCopy {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub close_tooltip: &'static str,
    pub source_all: &'static str,
    pub source_netease: &'static str,
    pub source_qq: &'static str,
    pub source_kugou: &'static str,
    pub source_kuwo: &'static str,
    pub source_migu: &'static str,
    pub source_itunes: &'static str,
    pub source_badge_wy: &'static str,
    pub source_badge_tx: &'static str,
    pub source_badge_kg: &'static str,
    pub source_badge_kw: &'static str,
    pub source_badge_mg: &'static str,
    pub source_badge_itunes: &'static str,
    pub query_placeholder: &'static str,
    pub search_label: &'static str,
    pub results_header: &'static str,
    pub artist_missing: &'static str,
    pub album_missing: &'static str,
    pub relevance_prefix: &'static str,
    pub searching_empty: &'static str,
    pub fields_header: &'static str,
    pub fill_empty_only_label: &'static str,
    pub field_title: &'static str,
    pub field_artist: &'static str,
    pub field_album: &'static str,
    pub field_year: &'static str,
    pub field_track: &'static str,
    pub field_genre: &'static str,
    pub field_album_artist: &'static str,
    pub field_artwork: &'static str,
    pub current_prefix: &'static str,
    pub fill_prefix: &'static str,
    pub not_entered: &'static str,
    pub select_left_hint: &'static str,
    pub source_missing_keep: &'static str,
    pub current_artwork: &'static str,
    pub matched_artwork: &'static str,
    pub loading_artwork: &'static str,
    pub embed_on_save_suffix: &'static str,
    pub embed_on_save_plain: &'static str,
    pub footer_note: &'static str,
    pub cancel_label: &'static str,
    pub fill_label: &'static str,
    pub capability_disabled_tooltip: &'static str,
}

impl MetadataMatchLocale {
    pub const fn copy(self) -> MetadataMatchCopy {
        match self {
            Self::ZhCn => MetadataMatchCopy {
                title: "搜索基本信息",
                subtitle: "多源并发检索，逐项预览后填入编辑器",
                close_tooltip: "关闭",
                source_all: "全部音源",
                source_netease: "网易云音乐",
                source_qq: "QQ 音乐",
                source_kugou: "酷狗音乐",
                source_kuwo: "酷我音乐",
                source_migu: "咪咕音乐",
                source_itunes: "iTunes / Apple",
                source_badge_wy: "网易云",
                source_badge_tx: "QQ",
                source_badge_kg: "酷狗",
                source_badge_kw: "酷我",
                source_badge_mg: "咪咕",
                source_badge_itunes: "iTunes",
                query_placeholder: "歌曲名 / 艺术家 / 专辑",
                search_label: "搜索",
                results_header: "搜索结果",
                artist_missing: "未提供艺术家",
                album_missing: "未提供专辑",
                relevance_prefix: "    相关度 ",
                searching_empty: "正在搜索…",
                fields_header: "选择要填入的字段",
                fill_empty_only_label: "仅填空白",
                field_title: "歌曲名",
                field_artist: "艺术家",
                field_album: "专辑名",
                field_year: "发行年份",
                field_track: "音轨号",
                field_genre: "流派",
                field_album_artist: "专辑艺术家",
                field_artwork: "封面",
                current_prefix: "当前   ",
                fill_prefix: "填入   ",
                not_entered: "未填写",
                select_left_hint: "请选择左侧结果",
                source_missing_keep: "来源未提供 · 保留当前值",
                current_artwork: "当前封面",
                matched_artwork: "匹配封面",
                loading_artwork: "正在加载…",
                embed_on_save_suffix: "\n保存后嵌入音频",
                embed_on_save_plain: "保存后嵌入音频",
                footer_note: "未勾选字段保持原值。填入后可继续编辑，点击「保存」才会写入文件。",
                cancel_label: "取消",
                fill_label: "填入所选字段",
                capability_disabled_tooltip: "当前能力未授权或不可用",
            },
            Self::EnUs => MetadataMatchCopy {
                title: "Find metadata",
                subtitle: "Multi-source search; review each field before filling the editor",
                close_tooltip: "Close",
                source_all: "All sources",
                source_netease: "NetEase Cloud Music",
                source_qq: "QQ Music",
                source_kugou: "KuGou",
                source_kuwo: "Kuwo",
                source_migu: "Migu",
                source_itunes: "iTunes / Apple",
                source_badge_wy: "NetEase",
                source_badge_tx: "QQ",
                source_badge_kg: "KuGou",
                source_badge_kw: "Kuwo",
                source_badge_mg: "Migu",
                source_badge_itunes: "iTunes",
                query_placeholder: "Track / Artist / Album",
                search_label: "Search",
                results_header: "Search results",
                artist_missing: "Artist unavailable",
                album_missing: "Album unavailable",
                relevance_prefix: "    Relevance ",
                searching_empty: "Searching…",
                fields_header: "Choose fields to fill",
                fill_empty_only_label: "Fill empty only",
                field_title: "Track title",
                field_artist: "Artists",
                field_album: "Album title",
                field_year: "Year",
                field_track: "Track #",
                field_genre: "Genre",
                field_album_artist: "Album artist",
                field_artwork: "Artwork",
                current_prefix: "Current   ",
                fill_prefix: "Use   ",
                not_entered: "Not entered",
                select_left_hint: "Select a result on the left",
                source_missing_keep: "Not provided · Keep current value",
                current_artwork: "Current artwork",
                matched_artwork: "Find artwork",
                loading_artwork: "Loading…",
                embed_on_save_suffix: "\nEmbedded in audio when saved",
                embed_on_save_plain: "Embedded in audio when saved",
                footer_note: "Unchecked fields are preserved. You can edit the result before saving it to the file.",
                cancel_label: "Cancel",
                fill_label: "Fill selected fields",
                capability_disabled_tooltip: "Unavailable until authorized by host",
            },
        }
    }
}

/// Host capability flags. Strictly fail-closed by default (all `false`).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MetadataMatchCapabilities {
    pub search: bool,
    pub preview_artwork: bool,
    pub fill: bool,
}

impl MetadataMatchCapabilities {
    pub const fn all_disabled() -> Self {
        Self {
            search: false,
            preview_artwork: false,
            fill: false,
        }
    }
}

/// Current track draft seed passed when opening the popup (`MetadataMatchPopup.qml:21-26`).
/// Note: `filename_stem` strips any directory prefix and final extension so
/// full local filesystem paths are never retained inside UI state.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MetadataMatchSeed {
    pub filename_stem: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub track: String,
    pub genre: String,
    pub album_artist: String,
    pub current_artwork: Option<ArtworkToken>,
}

fn is_placeholder_seed_tag(raw: &str) -> bool {
    let lower = raw.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    if matches!(
        lower.as_str(),
        "未知歌曲"
            | "未知标题"
            | "未知曲目"
            | "未知艺术家"
            | "未知歌手"
            | "未知专辑"
            | "未知"
            | "无标题"
            | "unknown"
            | "unknown artist"
            | "unknown album"
            | "unknown title"
            | "unknown track"
            | "<unknown>"
            | "[unknown]"
            | "untitled"
            | "no title"
            | "no artist"
            | "none"
    ) {
        return true;
    }
    for prefix in ["audio track", "audiotrack", "track", "音轨", "曲目"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = rest.trim_start_matches([' ', '_', '-', '#', '.']);
            if !rest.is_empty() && rest.len() <= 3 && rest.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn clean_filename_query(raw: &str) -> String {
    let stem = extract_filename_stem(raw);
    if stem.is_empty() {
        return String::new();
    }
    // Strip leading numeric track indices like `01. `, `01 - `, `1-02 `
    let mut s = stem.as_str().trim_start();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() && i < 3 {
        i += 1;
    }
    if i > 0 && i <= 3 {
        let mut idx = i;
        if idx < bytes.len() && bytes[idx] == b'-' {
            let mut j = idx + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() && (j - idx - 1) < 3 {
                j += 1;
            }
            if j > idx + 1 && j < bytes.len() && !bytes[j].is_ascii_digit() {
                idx = j;
            }
        }
        let rest = &s[idx..];
        if let Some(after) = rest.strip_prefix('.').or_else(|| rest.strip_prefix('_')) {
            let c = after.trim_start_matches([' ', '_', '-']);
            if !c.is_empty() {
                s = c;
            }
        } else {
            let trimmed_ws = rest.trim_start();
            if trimmed_ws.len() < rest.len() {
                let candidate = trimmed_ws
                    .strip_prefix('-')
                    .or_else(|| trimmed_ws.strip_prefix('–'))
                    .or_else(|| trimmed_ws.strip_prefix('—'))
                    .map(str::trim_start)
                    .filter(|c| !c.is_empty())
                    .unwrap_or(trimmed_ws);
                if !candidate.is_empty() {
                    s = candidate;
                }
            }
        }
    }
    let cleaned = if !s.contains(' ') && s.contains('_') {
        s.replace('_', " ")
    } else {
        s.to_owned()
    };
    sanitize_single_line(&cleaned, MAX_QUERY_CHARS)
}

impl MetadataMatchSeed {
    /// MusicTag-style query initialization:
    /// prefers clean `title + artist` tags (ignoring placeholder tags like `"未知歌曲"` / `"Track 01"`),
    /// and falls back to cleaned filename stem when tags are missing or placeholders.
    pub fn default_query(&self) -> String {
        let title = sanitize_single_line(&self.title, MAX_QUERY_CHARS);
        let artist = sanitize_single_line(&self.artist, MAX_QUERY_CHARS);
        let clean_title = (!is_placeholder_seed_tag(&title)).then_some(title);
        let clean_artist = (!is_placeholder_seed_tag(&artist)).then_some(artist);
        if let Some(t) = clean_title {
            return match clean_artist {
                Some(a) => join_non_empty(&[t, a], " "),
                None => t,
            };
        }
        let from_file = clean_filename_query(&self.filename_stem);
        if !from_file.is_empty() {
            return from_file;
        }
        clean_artist.unwrap_or_default()
    }

    pub fn current_field(&self, field: MetadataField) -> &str {
        match field {
            MetadataField::Title => &self.title,
            MetadataField::Artist => &self.artist,
            MetadataField::Album => &self.album,
            MetadataField::Year => &self.year,
            MetadataField::Track => &self.track,
            MetadataField::Genre => &self.genre,
            MetadataField::AlbumArtist => &self.album_artist,
            MetadataField::Artwork => "",
        }
    }
}

/// Candidate release entry keyed by exact opaque `key` (never list index).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MetadataCandidate {
    pub key: String,
    pub source: Option<MetadataSource>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub track: String,
    pub genre: String,
    pub album_artist: String,
    pub duration: String,
    pub score: u8,
}

impl MetadataCandidate {
    pub fn field_value(&self, field: MetadataField) -> Option<&str> {
        let raw = match field {
            MetadataField::Title => self.title.as_str(),
            MetadataField::Artist => self.artist.as_str(),
            MetadataField::Album => self.album.as_str(),
            MetadataField::Year => self.year.as_str(),
            MetadataField::Track => self.track.as_str(),
            MetadataField::Genre => self.genre.as_str(),
            MetadataField::AlbumArtist => self.album_artist.as_str(),
            MetadataField::Artwork => return None,
        };
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    /// Exact `MetadataMatchPopup.qml:109`.
    pub fn artist_display<'a>(&'a self, copy: &'a MetadataMatchCopy) -> &'a str {
        if self.artist.is_empty() {
            copy.artist_missing
        } else {
            &self.artist
        }
    }

    /// Exact `MetadataMatchPopup.qml:110`.
    pub fn album_display<'a>(&'a self, copy: &'a MetadataMatchCopy) -> &'a str {
        if self.album.is_empty() {
            copy.album_missing
        } else {
            &self.album
        }
    }

    /// Exact `MetadataMatchPopup.qml:111`: `(duration || "") + "    相关度 " + score + "%"`.
    pub fn meta_line(&self, copy: &MetadataMatchCopy) -> String {
        format!("{}{}{}%", self.duration, copy.relevance_prefix, self.score)
    }
}

/// Host-verified artwork preview state bound to `(generation, candidate_key)`.
/// Holds only an opaque [`ArtworkToken`], never a URL or local path.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MetadataArtworkState {
    pub generation: MetadataArtworkGeneration,
    pub candidate_key: Option<String>,
    pub busy: bool,
    pub token: Option<ArtworkToken>,
    pub width: u32,
    pub height: u32,
    pub error: Option<String>,
}

/// Immutable host snapshot fed to [`MetadataMatchModel::sync_snapshot`].
#[derive(Clone, Debug, PartialEq)]
pub struct MetadataMatchSnapshot {
    pub open: bool,
    pub generation: MetadataMatchGeneration,
    pub target: Option<MetadataTarget>,
    pub source: MetadataSource,
    pub seed: MetadataMatchSeed,
    pub busy: bool,
    pub candidates: Vec<MetadataCandidate>,
    pub artwork: MetadataArtworkState,
    pub error: Option<String>,
    pub capabilities: MetadataMatchCapabilities,
    pub theme: MetadataMatchTheme,
    pub locale: MetadataMatchLocale,
    pub motion_enabled: bool,
    pub motion_style: MetadataMatchMotionStyle,
    pub overlay_corner_radius: f32,
}

impl Default for MetadataMatchSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            generation: MetadataMatchGeneration(0),
            target: None,
            source: MetadataSource::default(),
            seed: MetadataMatchSeed::default(),
            busy: false,
            candidates: Vec::new(),
            artwork: MetadataArtworkState::default(),
            error: None,
            capabilities: MetadataMatchCapabilities::all_disabled(),
            theme: MetadataMatchTheme::default(),
            locale: MetadataMatchLocale::default(),
            motion_enabled: true,
            motion_style: MetadataMatchMotionStyle::default(),
            overlay_corner_radius: DEFAULT_OVERLAY_CORNER_RADIUS,
        }
    }
}

/// Sanitized non-empty text fields included in `FillSelected`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MetadataFillValues {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<String>,
    pub track: Option<String>,
    pub genre: Option<String>,
    pub album_artist: Option<String>,
}

impl MetadataFillValues {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.year.is_none()
            && self.track.is_none()
            && self.genre.is_none()
            && self.album_artist.is_none()
    }
}

/// Typed events emitted by the controlled UI. Never triggers network, I/O, or save.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MetadataMatchEvent {
    Search {
        target: MetadataTarget,
        source: MetadataSource,
        query: String,
        generation: MetadataMatchGeneration,
    },
    PreviewArtwork {
        target: MetadataTarget,
        candidate_key: String,
        generation: MetadataMatchGeneration,
    },
    /// Intent to fill the editor draft only; host must verify `(target, generation,
    /// candidate_key, fields, artwork_token, artwork_generation)` and MUST NOT save.
    FillSelected {
        target: MetadataTarget,
        generation: MetadataMatchGeneration,
        candidate_key: String,
        fields: MetadataFieldFlags,
        values: MetadataFillValues,
        artwork_token: Option<ArtworkToken>,
        artwork_generation: Option<MetadataArtworkGeneration>,
    },
    Dismiss {
        generation: MetadataMatchGeneration,
    },
}

/// Side-effect instructions returned from [`MetadataMatchModel::sync_snapshot`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SyncEffects {
    pub accepted: bool,
    pub generation_changed: bool,
    pub opened: bool,
    pub closed: bool,
    pub query_sync: Option<String>,
    pub close_source_menu: bool,
    pub reset_candidate_scroll: bool,
    pub candidates_changed: bool,
    pub artwork_changed: bool,
    pub stale_artwork_ignored: bool,
}

#[derive(Clone, Debug)]
struct PendingDismiss {
    generation: MetadataMatchGeneration,
    session_id: u64,
    ticket: MetadataMatchEventTicket,
    dispatched: bool,
}

#[derive(Clone, Debug)]
struct PendingFill {
    generation: MetadataMatchGeneration,
    session_id: u64,
    target: MetadataTarget,
    candidate_key: String,
    fields: MetadataFieldFlags,
    values: MetadataFillValues,
    artwork_token: Option<ArtworkToken>,
    artwork_generation: Option<MetadataArtworkGeneration>,
    ticket: MetadataMatchEventTicket,
    dispatched: bool,
}

/// Inert visual frame retained solely while the popup fades out (`!is_open`).
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedExitVisual {
    pub snapshot: MetadataMatchSnapshot,
    pub source_display: MetadataSource,
    pub query_display: String,
    pub selected_key: Option<String>,
    pub selected_fields: MetadataFieldFlags,
    pub active_artwork: Option<MetadataArtworkState>,
}

fn closed_snapshot_from(s: MetadataMatchSnapshot) -> MetadataMatchSnapshot {
    MetadataMatchSnapshot {
        open: false,
        generation: s.generation,
        theme: s.theme,
        locale: s.locale,
        motion_enabled: s.motion_enabled,
        motion_style: s.motion_style,
        overlay_corner_radius: s.overlay_corner_radius,
        capabilities: MetadataMatchCapabilities::all_disabled(),
        ..MetadataMatchSnapshot::default()
    }
}

/// Pure-std controlled state machine backing `ListenFreeMetadataMatchDialog`.
#[derive(Clone, Debug)]
pub struct MetadataMatchModel {
    snapshot: MetadataMatchSnapshot,
    source_draft: MetadataSource,
    query_draft: String,
    selected_key: Option<String>,
    selected_fields: MetadataFieldFlags,
    /// Minimum artwork generation accepted for the active selection. Bumped on
    /// every Search / source change / candidate switch so stale previews (even
    /// for the same candidate key) cannot masquerade as fresh artwork.
    artwork_generation_floor: MetadataArtworkGeneration,
    input_session_id: u64,
    next_session_id: u64,
    next_event_seq: u64,
    latest_search_ticket: Option<MetadataMatchEventTicket>,
    latest_preview_ticket: Option<MetadataMatchEventTicket>,
    dismiss_pending: Option<PendingDismiss>,
    fill_pending: Option<PendingFill>,
    pending_open_focus: bool,
    pending_return_focus: bool,
    exit_visual: Option<RetainedExitVisual>,
}

impl MetadataMatchModel {
    pub fn new(initial: MetadataMatchSnapshot) -> Self {
        let sanitized = sanitize_snapshot(initial);
        let initial_open = sanitized.open && sanitized.target.is_some();
        let snapshot = if initial_open {
            sanitized
        } else {
            closed_snapshot_from(sanitized)
        };
        let query_draft = if initial_open {
            snapshot.seed.default_query()
        } else {
            String::new()
        };
        let source_draft = snapshot.source;
        let (input_session_id, next_session_id) = if initial_open { (1, 2) } else { (0, 1) };
        Self {
            snapshot,
            source_draft,
            query_draft,
            selected_key: None,
            selected_fields: MetadataFieldFlags::all(),
            artwork_generation_floor: MetadataArtworkGeneration(0),
            input_session_id,
            next_session_id,
            next_event_seq: 1,
            latest_search_ticket: None,
            latest_preview_ticket: None,
            dismiss_pending: None,
            fill_pending: None,
            pending_open_focus: initial_open,
            pending_return_focus: false,
            exit_visual: None,
        }
    }

    fn alloc_session_id(&mut self) -> u64 {
        let id = self.next_session_id.max(1);
        self.next_session_id = id.saturating_add(1);
        id
    }

    fn alloc_event_ticket(&mut self) -> Option<MetadataMatchEventTicket> {
        if !self.snapshot.open || self.input_session_id == 0 {
            return None;
        }
        let seq = self.next_event_seq.max(1);
        self.next_event_seq = seq.saturating_add(1);
        Some(MetadataMatchEventTicket {
            generation: self.snapshot.generation,
            session_id: self.input_session_id,
            seq,
        })
    }

    fn clear_pending_events(&mut self) {
        self.latest_search_ticket = None;
        self.latest_preview_ticket = None;
        self.dismiss_pending = None;
        self.fill_pending = None;
    }

    fn bump_artwork_floor(&mut self) {
        self.artwork_generation_floor = MetadataArtworkGeneration(
            self.snapshot
                .artwork
                .generation
                .0
                .max(self.artwork_generation_floor.0)
                .saturating_add(1),
        );
    }

    fn reset_selection_and_artwork(&mut self) {
        self.selected_key = None;
        self.selected_fields = MetadataFieldFlags::all();
        self.latest_preview_ticket = None;
        self.fill_pending = None;
        self.bump_artwork_floor();
    }

    pub fn snapshot(&self) -> &MetadataMatchSnapshot {
        &self.snapshot
    }

    pub fn generation(&self) -> MetadataMatchGeneration {
        self.snapshot.generation
    }

    /// Next safe artwork generation for the host to assign when starting or
    /// cancelling a preview, guaranteed >= `artwork_generation_floor` so
    /// switching sources or rapid searches never permanently desync preview epochs.
    pub fn next_host_artwork_generation(&self) -> MetadataArtworkGeneration {
        MetadataArtworkGeneration(
            self.snapshot
                .artwork
                .generation
                .0
                .max(self.artwork_generation_floor.0)
                .saturating_add(1),
        )
    }

    pub fn target(&self) -> Option<&MetadataTarget> {
        self.snapshot.target.as_ref()
    }

    pub fn input_session_id(&self) -> u64 {
        self.input_session_id
    }

    pub fn matches_session(&self, generation: MetadataMatchGeneration, session_id: u64) -> bool {
        self.snapshot.open
            && self.snapshot.target.is_some()
            && self.snapshot.generation == generation
            && self.input_session_id == session_id
            && session_id != 0
    }

    pub fn query_input_binding(&self) -> Option<QueryInputBinding> {
        if !self.snapshot.open || self.snapshot.target.is_none() || self.input_session_id == 0 {
            return None;
        }
        Some(QueryInputBinding {
            generation: self.snapshot.generation,
            session_id: self.input_session_id,
        })
    }

    pub fn can_focus_for_binding(&self, binding: QueryInputBinding) -> bool {
        binding.is_valid_for(self)
    }

    pub fn can_return_focus_for_generation(
        &self,
        closed_generation: MetadataMatchGeneration,
    ) -> bool {
        !self.snapshot.open && self.snapshot.generation == closed_generation
    }

    pub fn is_open(&self) -> bool {
        self.snapshot.open
    }

    pub fn source_draft(&self) -> MetadataSource {
        self.source_draft
    }

    pub fn query_draft(&self) -> &str {
        &self.query_draft
    }

    pub fn selected_key(&self) -> Option<&str> {
        self.selected_key.as_deref()
    }

    pub fn selected_fields(&self) -> MetadataFieldFlags {
        self.selected_fields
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
    /// - Closed -> open requires strictly increasing `generation > current` and a
    ///   valid `target` (closed generations can never resurrect).
    /// - Open -> open with the same generation rejects any `target` swap.
    /// - `incoming.generation > self.snapshot.generation`: full session reset with
    ///   a new `input_session_id`, cleared selection/artwork floor/pending tickets.
    /// - Open -> open same generation:
    ///   - `artwork.generation < current.artwork.generation` is ignored without
    ///     rolling back newer artwork or revoking valid pending tickets.
    ///   - Changing `source` or removing the selected candidate clears stale
    ///     selection, resets `selected_fields`, bumps `artwork_generation_floor`,
    ///     and revokes pending preview/fill tickets.
    ///   - Reordering candidates preserves selection, artwork, and valid fill ticket
    ///     when the selected candidate's fields remain identical.
    pub fn sync_snapshot(&mut self, incoming: MetadataMatchSnapshot) -> SyncEffects {
        let mut fx = SyncEffects::default();
        if incoming.generation < self.snapshot.generation {
            return fx;
        }

        let mut next = sanitize_snapshot(incoming);
        let was_open = self.snapshot.open;
        let gen_changed = next.generation > self.snapshot.generation;

        // Closed generations may never resurrect; opening requires strictly higher generation.
        if !was_open && next.open && !gen_changed {
            return fx;
        }

        // Open snapshots require a valid non-empty target identity (fail-closed).
        if next.open && next.target.is_none() {
            return fx;
        }

        // Same-generation target swap is forbidden.
        if was_open && next.open && !gen_changed && next.target != self.snapshot.target {
            return fx;
        }

        fx.accepted = true;
        fx.generation_changed = gen_changed;

        if was_open && !next.open {
            self.exit_visual = Some(RetainedExitVisual {
                snapshot: self.snapshot.clone(),
                source_display: self.source_draft,
                query_display: self.query_draft.clone(),
                selected_key: self.selected_key.clone(),
                selected_fields: self.selected_fields,
                active_artwork: self.active_artwork().cloned(),
            });
            self.snapshot = closed_snapshot_from(next);
            self.source_draft = MetadataSource::default();
            self.query_draft.clear();
            self.selected_key = None;
            self.selected_fields = MetadataFieldFlags::all();
            self.artwork_generation_floor = MetadataArtworkGeneration(0);
            self.input_session_id = 0;
            self.clear_pending_events();
            self.pending_open_focus = false;
            self.pending_return_focus = true;
            fx.closed = true;
            fx.close_source_menu = true;
            fx.query_sync = Some(String::new());
            fx.reset_candidate_scroll = true;
            fx.candidates_changed = true;
            fx.artwork_changed = true;
            return fx;
        }

        if next.open {
            self.exit_visual = None;
        }

        if !was_open && next.open {
            fx.opened = true;
            fx.close_source_menu = true;
            self.pending_open_focus = true;
            self.pending_return_focus = false;
            self.clear_pending_events();
            self.source_draft = next.source;
            self.selected_key = None;
            self.selected_fields = MetadataFieldFlags::all();
            self.artwork_generation_floor = MetadataArtworkGeneration(0);
            self.input_session_id = self.alloc_session_id();
            let q = next.seed.default_query();
            self.query_draft = q.clone();
            fx.query_sync = Some(q);
            fx.reset_candidate_scroll = true;
            fx.candidates_changed = true;
            fx.artwork_changed = true;
            self.snapshot = next;
            return fx;
        }

        if !next.open {
            // Closed -> closed update (theme/locale/motion/generation bump only).
            self.input_session_id = 0;
            self.clear_pending_events();
            self.snapshot = closed_snapshot_from(next);
            return fx;
        }

        if gen_changed {
            self.clear_pending_events();
            self.source_draft = next.source;
            self.selected_key = None;
            self.selected_fields = MetadataFieldFlags::all();
            self.artwork_generation_floor = MetadataArtworkGeneration(0);
            self.input_session_id = self.alloc_session_id();
            self.pending_open_focus = true;
            self.pending_return_focus = false;
            let q = next.seed.default_query();
            self.query_draft = q.clone();
            fx.query_sync = Some(q);
            fx.close_source_menu = true;
            fx.reset_candidate_scroll = true;
            fx.candidates_changed = true;
            fx.artwork_changed = true;
            self.snapshot = next;
            return fx;
        }

        let source_changed = next.source != self.snapshot.source;
        if source_changed {
            self.source_draft = next.source;
        }
        fx.candidates_changed = self.snapshot.candidates != next.candidates;

        // Protect artwork against out-of-order stale artwork generations.
        if next.artwork.generation < self.snapshot.artwork.generation {
            fx.stale_artwork_ignored = true;
            next.artwork = self.snapshot.artwork.clone();
        } else if self.snapshot.artwork != next.artwork {
            fx.artwork_changed = true;
        }

        self.snapshot = next;

        // Invalidate selection if the host switched sources or dropped the selected candidate.
        if source_changed || (self.selected_key.is_some() && self.selected_candidate().is_none()) {
            self.reset_selection_and_artwork();
            fx.close_source_menu = source_changed;
            fx.reset_candidate_scroll = source_changed;
        }

        // Prune invalidated pending tickets without disturbing valid undispatched ones.
        if self
            .dismiss_pending
            .as_ref()
            .is_some_and(|p| p.dispatched || !self.matches_session(p.generation, p.session_id))
        {
            self.dismiss_pending = None;
        }
        if !self.snapshot.capabilities.search {
            self.latest_search_ticket = None;
        }
        if !self.can_preview_artwork() || self.selected_candidate().is_none() {
            self.latest_preview_ticket = None;
        }
        let fill_still_valid = match self.fill_pending.as_ref() {
            None => true,
            Some(p) => {
                !p.dispatched
                    && self.matches_session(p.generation, p.session_id)
                    && self.matches_pending_fill(p)
            }
        };
        if !fill_still_valid {
            self.fill_pending = None;
        }

        fx
    }

    pub fn set_query_draft(&mut self, value: &str) -> String {
        let cleaned = sanitize_query_input(value, MAX_QUERY_CHARS);
        self.query_draft = cleaned.clone();
        cleaned
    }

    pub fn set_query_draft_for_binding(
        &mut self,
        binding: QueryInputBinding,
        value: &str,
    ) -> Option<String> {
        if !binding.is_valid_for(self) {
            return None;
        }
        Some(self.set_query_draft(value))
    }

    /// Resolves effective search query (`query_draft` or `seed.default_query()`).
    pub fn effective_search_query(&self) -> String {
        let trimmed = self.query_draft.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.snapshot.seed.default_query()
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        let key = self.selected_key.as_deref()?;
        self.snapshot.candidates.iter().position(|c| c.key == key)
    }

    pub fn selected_candidate(&self) -> Option<&MetadataCandidate> {
        self.selected_index()
            .and_then(|idx| self.snapshot.candidates.get(idx))
    }

    /// Active artwork state ONLY when popup is open, the selected candidate
    /// still exists, `artwork.candidate_key == selected_key`, and
    /// `artwork.generation` is nonzero and at or above `artwork_generation_floor`.
    pub fn active_artwork(&self) -> Option<&MetadataArtworkState> {
        if !self.snapshot.open {
            return None;
        }
        let selected_key = self.selected_key.as_deref()?;
        let _ = self.selected_candidate()?;
        let art = &self.snapshot.artwork;
        if art.generation.0 == 0 || art.generation < self.artwork_generation_floor {
            return None;
        }
        if art.candidate_key.as_deref() != Some(selected_key) {
            return None;
        }
        Some(art)
    }

    /// Ready artwork token & generation matching the active selected candidate.
    pub fn active_artwork_ready(&self) -> Option<(&ArtworkToken, MetadataArtworkGeneration)> {
        let art = self.active_artwork()?;
        if art.busy {
            return None;
        }
        let token = art.token.as_ref()?;
        Some((token, art.generation))
    }

    pub fn is_active_artwork_busy(&self) -> bool {
        self.active_artwork().is_some_and(|art| art.busy)
    }

    pub fn is_field_available(&self, field: MetadataField) -> bool {
        let Some(candidate) = self.selected_candidate() else {
            return false;
        };
        match field {
            MetadataField::Artwork => self.active_artwork_ready().is_some(),
            _ => candidate.field_value(field).is_some(),
        }
    }

    pub fn is_field_checked(&self, field: MetadataField) -> bool {
        self.is_field_available(field) && self.selected_fields.get(field)
    }

    pub fn can_search(&self) -> bool {
        self.snapshot.open
            && self.snapshot.target.is_some()
            && self.snapshot.capabilities.search
            && !self.effective_search_query().is_empty()
    }

    pub fn can_select_source(&self) -> bool {
        self.snapshot.open && self.snapshot.target.is_some() && self.snapshot.capabilities.search
    }

    pub fn can_preview_artwork(&self) -> bool {
        self.snapshot.open
            && self.snapshot.target.is_some()
            && self.snapshot.capabilities.preview_artwork
    }

    /// Computes effective checked field flags + sanitized values + optional
    /// verified artwork token/generation matching `MetadataMatchPopup.qml:37-40, 185`.
    pub fn effective_fill_payload(
        &self,
    ) -> Option<(
        MetadataTarget,
        String,
        MetadataFieldFlags,
        MetadataFillValues,
        Option<ArtworkToken>,
        Option<MetadataArtworkGeneration>,
    )> {
        if !self.snapshot.open || !self.snapshot.capabilities.fill {
            return None;
        }
        let target = self.snapshot.target.as_ref()?.clone();
        let candidate = self.selected_candidate()?;
        if self.is_active_artwork_busy() && self.selected_fields.artwork {
            return None;
        }

        let mut flags = MetadataFieldFlags::none();
        let mut values = MetadataFillValues::default();

        if self.selected_fields.title
            && let Some(v) = candidate.field_value(MetadataField::Title)
        {
            flags.title = true;
            values.title = Some(v.to_string());
        }
        if self.selected_fields.artist
            && let Some(v) = candidate.field_value(MetadataField::Artist)
        {
            flags.artist = true;
            values.artist = Some(v.to_string());
        }
        if self.selected_fields.album
            && let Some(v) = candidate.field_value(MetadataField::Album)
        {
            flags.album = true;
            values.album = Some(v.to_string());
        }
        if self.selected_fields.year
            && let Some(v) = candidate.field_value(MetadataField::Year)
        {
            flags.year = true;
            values.year = Some(v.to_string());
        }
        if self.selected_fields.track
            && let Some(v) = candidate.field_value(MetadataField::Track)
        {
            flags.track = true;
            values.track = Some(v.to_string());
        }
        if self.selected_fields.genre
            && let Some(v) = candidate.field_value(MetadataField::Genre)
        {
            flags.genre = true;
            values.genre = Some(v.to_string());
        }
        if self.selected_fields.album_artist
            && let Some(v) = candidate.field_value(MetadataField::AlbumArtist)
        {
            flags.album_artist = true;
            values.album_artist = Some(v.to_string());
        }
        let (artwork_token, artwork_generation) = if self.selected_fields.artwork {
            if let Some((tok, agen)) = self.active_artwork_ready() {
                flags.artwork = true;
                (Some(tok.clone()), Some(agen))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        if !flags.any() || (values.is_empty() && artwork_token.is_none()) {
            return None;
        }
        Some((
            target,
            candidate.key.clone(),
            flags,
            values,
            artwork_token,
            artwork_generation,
        ))
    }

    pub fn can_fill(&self) -> bool {
        self.effective_fill_payload().is_some()
    }

    fn matches_pending_fill(&self, p: &PendingFill) -> bool {
        let Some((target, key, fields, values, tok, agen)) = self.effective_fill_payload() else {
            return false;
        };
        target == p.target
            && key == p.candidate_key
            && fields == p.fields
            && values == p.values
            && tok == p.artwork_token
            && agen == p.artwork_generation
    }

    /// Toggles one field checkbox only when open and currently available.
    /// Revokes any pending undispatched FillSelected ticket because selection changed.
    pub fn toggle_field(&mut self, field: MetadataField, checked: bool) -> bool {
        if !self.snapshot.open || !self.is_field_available(field) {
            return false;
        }
        let prev = self.selected_fields.get(field);
        if prev == checked {
            return false;
        }
        self.selected_fields.set(field, checked);
        self.fill_pending = None;
        true
    }

    /// MusicTag-style helper: checks ONLY fields whose current track value is
    /// empty (or placeholder) and leaves already-populated fields untouched.
    pub fn select_empty_fields_only(&mut self) -> bool {
        if !self.snapshot.open || self.selected_candidate().is_none() {
            return false;
        }
        let mut next = MetadataFieldFlags::none();
        for field in MetadataField::ALL_FIELDS {
            let empty_in_seed = match field {
                MetadataField::Artwork => self.snapshot.seed.current_artwork.is_none(),
                _ => is_placeholder_seed_tag(self.snapshot.seed.current_field(field)),
            };
            if empty_in_seed {
                next.set(field, true);
            }
        }
        if next == self.selected_fields {
            return false;
        }
        self.selected_fields = next;
        self.fill_pending = None;
        true
    }

    /// Switches source dropdown (`MetadataMatchPopup.qml:72`), immediately clearing
    /// stale selection and artwork associations before issuing `Search` when authorized.
    pub fn select_source_ticketed(
        &mut self,
        source: MetadataSource,
        expected_generation: MetadataMatchGeneration,
    ) -> Option<(MetadataMatchEventTicket, MetadataMatchEvent)> {
        if !self.can_select_source() || self.snapshot.generation != expected_generation {
            return None;
        }
        self.source_draft = source;
        self.reset_selection_and_artwork();
        self.submit_search_ticketed(expected_generation)
    }

    pub fn submit_search_ticketed(
        &mut self,
        expected_generation: MetadataMatchGeneration,
    ) -> Option<(MetadataMatchEventTicket, MetadataMatchEvent)> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        if !self.can_search() {
            return None;
        }
        let target = self.snapshot.target.clone()?;
        let query = self.effective_search_query();
        if query.is_empty() {
            return None;
        }
        let ticket = self.alloc_event_ticket()?;
        self.reset_selection_and_artwork();
        self.latest_search_ticket = Some(ticket);
        Some((
            ticket,
            MetadataMatchEvent::Search {
                target,
                source: self.source_draft,
                query,
                generation: self.snapshot.generation,
            },
        ))
    }

    pub fn submit_search_for_binding(
        &mut self,
        binding: QueryInputBinding,
    ) -> Option<(MetadataMatchEventTicket, MetadataMatchEvent)> {
        if !binding.is_valid_for(self) {
            return None;
        }
        self.submit_search_ticketed(binding.generation)
    }

    pub fn submit_search(
        &mut self,
        expected_generation: MetadataMatchGeneration,
    ) -> Option<MetadataMatchEvent> {
        self.submit_search_ticketed(expected_generation)
            .map(|(_, ev)| ev)
    }

    /// Selects a candidate by exact key (`MetadataMatchPopup.qml:28-31`), resets
    /// `selected_fields` to all 4, bumps `artwork_generation_floor` so prior
    /// previews (even for the same key) are rejected, and emits `PreviewArtwork`
    /// only when `capabilities.preview_artwork` is enabled.
    pub fn select_candidate_ticketed(
        &mut self,
        key: &str,
        expected_generation: MetadataMatchGeneration,
    ) -> (bool, Option<(MetadataMatchEventTicket, MetadataMatchEvent)>) {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return (false, None);
        }
        if key.is_empty() || !self.snapshot.candidates.iter().any(|c| c.key == key) {
            return (false, None);
        }
        let Some(target) = self.snapshot.target.clone() else {
            return (false, None);
        };
        self.selected_key = Some(key.to_string());
        self.selected_fields = MetadataFieldFlags::all();
        self.fill_pending = None;
        self.latest_preview_ticket = None;
        self.bump_artwork_floor();

        if !self.snapshot.capabilities.preview_artwork {
            return (true, None);
        }
        let Some(ticket) = self.alloc_event_ticket() else {
            return (true, None);
        };
        self.latest_preview_ticket = Some(ticket);
        (
            true,
            Some((
                ticket,
                MetadataMatchEvent::PreviewArtwork {
                    target,
                    candidate_key: key.to_string(),
                    generation: self.snapshot.generation,
                },
            )),
        )
    }

    pub fn step_candidate_selection_ticketed(
        &mut self,
        down: bool,
        expected_generation: MetadataMatchGeneration,
    ) -> Option<(
        usize,
        Option<(MetadataMatchEventTicket, MetadataMatchEvent)>,
    )> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        let count = self.snapshot.candidates.len();
        if count == 0 {
            return None;
        }
        let curr = self.selected_index();
        let next_idx = match (curr, down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(i), true) => (i + 1).min(count - 1),
            (Some(i), false) => i.saturating_sub(1),
        };
        if curr == Some(next_idx) {
            return None;
        }
        let next_key = self.snapshot.candidates[next_idx].key.clone();
        let (changed, ev) = self.select_candidate_ticketed(&next_key, expected_generation);
        changed.then_some((next_idx, ev))
    }

    /// Requests filling the editor draft (never triggers saving). Deduplicates
    /// identical pending requests within the same session until invalidated or revoked.
    pub fn request_fill_ticketed(
        &mut self,
        expected_generation: MetadataMatchGeneration,
        expected_target: &MetadataTarget,
        expected_key: &str,
        expected_artwork_generation: Option<MetadataArtworkGeneration>,
    ) -> Option<(MetadataMatchEventTicket, MetadataMatchEvent)> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        let (target, key, fields, values, artwork_token, artwork_generation) =
            self.effective_fill_payload()?;
        if target != *expected_target
            || key != expected_key
            || artwork_generation != expected_artwork_generation
        {
            return None;
        }
        if let Some(existing) = self.fill_pending.as_ref()
            && existing.generation == expected_generation
            && existing.session_id == self.input_session_id
            && existing.target == target
            && existing.candidate_key == key
            && existing.fields == fields
            && existing.values == values
            && existing.artwork_token == artwork_token
            && existing.artwork_generation == artwork_generation
        {
            return None;
        }
        let ticket = self.alloc_event_ticket()?;
        self.fill_pending = Some(PendingFill {
            generation: expected_generation,
            session_id: self.input_session_id,
            target: target.clone(),
            candidate_key: key.clone(),
            fields,
            values: values.clone(),
            artwork_token: artwork_token.clone(),
            artwork_generation,
            ticket,
            dispatched: false,
        });
        Some((
            ticket,
            MetadataMatchEvent::FillSelected {
                target,
                generation: expected_generation,
                candidate_key: key,
                fields,
                values,
                artwork_token,
                artwork_generation,
            },
        ))
    }

    pub fn request_dismiss_ticketed(
        &mut self,
        expected_generation: MetadataMatchGeneration,
    ) -> Option<(MetadataMatchEventTicket, MetadataMatchEvent)> {
        if !self.snapshot.open || self.snapshot.generation != expected_generation {
            return None;
        }
        if self.dismiss_pending.as_ref().is_some_and(|p| {
            p.generation == expected_generation && p.session_id == self.input_session_id
        }) {
            return None;
        }
        let ticket = self.alloc_event_ticket()?;
        self.dismiss_pending = Some(PendingDismiss {
            generation: expected_generation,
            session_id: self.input_session_id,
            ticket,
            dispatched: false,
        });
        Some((
            ticket,
            MetadataMatchEvent::Dismiss {
                generation: expected_generation,
            },
        ))
    }

    pub fn revoke_pending_ticket(&mut self, ticket: MetadataMatchEventTicket) -> bool {
        let mut revoked = false;
        if self.latest_search_ticket == Some(ticket) {
            self.latest_search_ticket = None;
            revoked = true;
        }
        if self.latest_preview_ticket == Some(ticket) {
            self.latest_preview_ticket = None;
            revoked = true;
        }
        if self
            .dismiss_pending
            .as_ref()
            .is_some_and(|p| p.ticket == ticket && !p.dispatched)
        {
            self.dismiss_pending = None;
            revoked = true;
        }
        if self
            .fill_pending
            .as_ref()
            .is_some_and(|p| p.ticket == ticket && !p.dispatched)
        {
            self.fill_pending = None;
            revoked = true;
        }
        revoked
    }

    /// Re-validates a deferred event immediately before invoking the host handler.
    pub fn authorize_deferred_event(
        &mut self,
        event: &MetadataMatchEvent,
        ticket: MetadataMatchEventTicket,
    ) -> bool {
        if ticket.session_id == 0
            || ticket.seq == 0
            || !self.matches_session(ticket.generation, ticket.session_id)
        {
            return false;
        }
        match event {
            MetadataMatchEvent::Search {
                target,
                source,
                query,
                generation,
            } => {
                if *generation != ticket.generation
                    || self.snapshot.target.as_ref() != Some(target)
                    || !self.snapshot.capabilities.search
                    || *source != self.source_draft
                    || query.trim().is_empty()
                    || self.latest_search_ticket != Some(ticket)
                {
                    return false;
                }
                self.latest_search_ticket = None;
                true
            }
            MetadataMatchEvent::PreviewArtwork {
                target,
                candidate_key,
                generation,
            } => {
                if *generation != ticket.generation
                    || self.snapshot.target.as_ref() != Some(target)
                    || !self.can_preview_artwork()
                    || self.selected_key.as_deref() != Some(candidate_key.as_str())
                    || !self
                        .snapshot
                        .candidates
                        .iter()
                        .any(|c| c.key == *candidate_key)
                    || self.latest_preview_ticket != Some(ticket)
                {
                    return false;
                }
                self.latest_preview_ticket = None;
                true
            }
            MetadataMatchEvent::FillSelected {
                target,
                generation,
                candidate_key,
                fields,
                values,
                artwork_token,
                artwork_generation,
            } => {
                if *generation != ticket.generation {
                    return false;
                }
                let Some((cur_target, cur_key, cur_fields, cur_values, cur_tok, cur_agen)) =
                    self.effective_fill_payload()
                else {
                    return false;
                };
                if *target != cur_target
                    || *candidate_key != cur_key
                    || *fields != cur_fields
                    || *values != cur_values
                    || *artwork_token != cur_tok
                    || *artwork_generation != cur_agen
                {
                    return false;
                }
                let Some(pending) = self.fill_pending.as_mut() else {
                    return false;
                };
                if pending.ticket != ticket
                    || pending.dispatched
                    || pending.generation != *generation
                    || pending.session_id != ticket.session_id
                    || pending.target != *target
                    || pending.candidate_key != *candidate_key
                    || pending.fields != *fields
                    || pending.values != *values
                    || pending.artwork_token != *artwork_token
                    || pending.artwork_generation != *artwork_generation
                {
                    return false;
                }
                pending.dispatched = true;
                true
            }
            MetadataMatchEvent::Dismiss { generation } => {
                if *generation != ticket.generation {
                    return false;
                }
                let Some(pending) = self.dismiss_pending.as_mut() else {
                    return false;
                };
                if pending.ticket != ticket
                    || pending.dispatched
                    || pending.generation != *generation
                    || pending.session_id != ticket.session_id
                {
                    return false;
                }
                pending.dispatched = true;
                true
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Formatting & sanitization helpers
// ---------------------------------------------------------------------------

/// Mirrors `MetadataMatchPopup.qml:23-24`: strips any `/` or `\` directory
/// prefix and removes the final `.ext` suffix.
pub fn extract_filename_stem(raw: &str) -> String {
    let cleaned = sanitize_single_line(raw, MAX_QUERY_CHARS);
    if cleaned.is_empty() {
        return String::new();
    }
    let after_slash = cleaned.rsplit(['/', '\\']).next().unwrap_or(&cleaned);
    let stem = match after_slash.rfind('.') {
        Some(idx) => &after_slash[..idx],
        None => after_slash,
    };
    sanitize_single_line(stem, MAX_QUERY_CHARS)
}

/// Validates opaque `MetadataTarget.target_key` (non-empty, no URI schemes,
/// slashes, backslashes, whitespace, or control chars).
pub fn sanitize_opaque_target_key(raw: &str) -> Option<String> {
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    if raw.is_empty() || raw.chars().count() > MAX_TARGET_KEY_CHARS {
        return None;
    }
    if raw.contains("://") || raw.contains('/') || raw.contains('\\') || raw == ".." || raw == "." {
        return None;
    }
    Some(raw.to_string())
}

/// Sanitizes live editable query text without stripping trailing or repeated spaces.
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

/// Formats `MetadataMatchPopup.qml:173` status text for the artwork card.
pub fn format_artwork_status(
    copy: &MetadataMatchCopy,
    artwork: Option<&MetadataArtworkState>,
) -> String {
    let Some(art) = artwork else {
        return copy.select_left_hint.to_string();
    };
    if art.busy {
        return copy.loading_artwork.to_string();
    }
    if let Some(err) = art.error.as_deref()
        && !err.is_empty()
    {
        return err.to_string();
    }
    if art.token.is_some() {
        if art.width > 0 && art.height > 0 {
            return format!(
                "{} × {}{}",
                art.width, art.height, copy.embed_on_save_suffix
            );
        }
        return copy.embed_on_save_plain.to_string();
    }
    copy.select_left_hint.to_string()
}

fn sanitize_snapshot(mut s: MetadataMatchSnapshot) -> MetadataMatchSnapshot {
    s.target = s
        .target
        .and_then(|t| MetadataTarget::new(t.track_id, t.target_key));
    s.seed.filename_stem = extract_filename_stem(&s.seed.filename_stem);
    s.seed.title = sanitize_single_line(&s.seed.title, MAX_QUERY_CHARS);
    s.seed.artist = sanitize_single_line(&s.seed.artist, MAX_QUERY_CHARS);
    s.seed.album = sanitize_single_line(&s.seed.album, MAX_QUERY_CHARS);
    s.seed.year = sanitize_single_line(&s.seed.year, 32);
    s.seed.track = sanitize_single_line(&s.seed.track, 32);
    s.seed.genre = sanitize_single_line(&s.seed.genre, MAX_QUERY_CHARS);
    s.seed.album_artist = sanitize_single_line(&s.seed.album_artist, MAX_QUERY_CHARS);
    s.seed.current_artwork = s
        .seed
        .current_artwork
        .and_then(|tok| ArtworkToken::parse(tok.as_str()));

    let mut seen_keys = HashSet::new();
    s.candidates.retain_mut(|c| {
        c.key = sanitize_single_line(&c.key, MAX_KEY_CHARS);
        c.title = sanitize_single_line(&c.title, MAX_TEXT_CHARS);
        c.artist = sanitize_single_line(&c.artist, MAX_TEXT_CHARS);
        c.album = sanitize_single_line(&c.album, MAX_TEXT_CHARS);
        c.year = sanitize_single_line(&c.year, 32);
        c.track = sanitize_single_line(&c.track, 32);
        c.genre = sanitize_single_line(&c.genre, MAX_TEXT_CHARS);
        c.album_artist = sanitize_single_line(&c.album_artist, MAX_TEXT_CHARS);
        c.duration = sanitize_single_line(&c.duration, MAX_DURATION_CHARS);
        c.score = c.score.min(100);
        if c.key.is_empty() {
            return false;
        }
        seen_keys.insert(c.key.clone())
    });

    s.artwork.candidate_key = sanitize_optional_text(s.artwork.candidate_key, MAX_KEY_CHARS);
    s.artwork.token = s
        .artwork
        .token
        .and_then(|tok| ArtworkToken::parse(tok.as_str()));
    s.artwork.error = s.artwork.error.and_then(|e| {
        let clean = sanitize_multiline(&e, MAX_ERROR_CHARS);
        (!clean.is_empty()).then_some(clean)
    });

    s.error = s.error.and_then(|e| {
        let clean = sanitize_multiline(&e, MAX_ERROR_CHARS);
        (!clean.is_empty()).then_some(clean)
    });

    if !s.overlay_corner_radius.is_finite() || s.overlay_corner_radius < 0.0 {
        s.overlay_corner_radius = DEFAULT_OVERLAY_CORNER_RADIUS;
    }

    s
}
