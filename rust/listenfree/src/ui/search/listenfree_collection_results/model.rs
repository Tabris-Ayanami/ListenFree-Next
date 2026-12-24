//! Controlled state model, structured dataset/item identities, localized
//! empty-state copy, scroll restoration rules, and sparse animation tracking
//! for ListenFree's original `SearchPage` collection results grid.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SearchPage.qml` (lines 13-38, 100-125, 178-198)
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml` (lines 69-76)
//! - `music_player_desktop/components/ScrollPosition.qml` (lines 11-50)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::layout::{
    self, CollectionGridLayout, CollectionPalette, TileInteractionState, TileScaleAnimator,
};

// ---------------------------------------------------------------------------
// Exact localized strings (`SearchPage.qml:189, 193`, `en_US.json`)
// ---------------------------------------------------------------------------

pub const TEXT_EMPTY_PREFIX_ZH: &str = "没有找到“";
pub const TEXT_EMPTY_SUFFIX_ZH: &str = "”";
pub const TEXT_EMPTY_HINT_ZH: &str = "换一个关键词，或切换平台和分类。";

pub const TEXT_EMPTY_PREFIX_EN: &str = "No results for “";
pub const TEXT_EMPTY_SUFFIX_EN: &str = "”";
pub const TEXT_EMPTY_HINT_EN: &str = "Try another search term, provider or category.";

/// Standard ListenFree platform identifiers (mirrors `SearchPage.qml:16`).
pub const PROVIDER_KW: &str = "kw";
pub const PROVIDER_KG: &str = "kg";
pub const PROVIDER_TX: &str = "tx";
pub const PROVIDER_WY: &str = "wy";
pub const PROVIDER_MG: &str = "mg";
pub const PROVIDER_BILI: &str = "bili";

// ---------------------------------------------------------------------------
// Structured identities (collision-free; never colon-concatenated)
// ---------------------------------------------------------------------------

/// Provider identifier for a search dataset or collection item.
/// Stored structurally rather than joined into a delimiter-separated key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProviderId(String);

impl ProviderId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into().trim().to_string())
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Online search category matching `SearchPage.qml:18, 21, 103`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CollectionCategory {
    #[default]
    Songs,
    Playlists,
    Albums,
}

impl CollectionCategory {
    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Songs => "songs",
            Self::Playlists => "playlists",
            Self::Albums => "albums",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "songs" => Some(Self::Songs),
            "playlists" => Some(Self::Playlists),
            "albums" => Some(Self::Albums),
            _ => None,
        }
    }

    /// Matches `SearchPage.qml:103`: `collectionGrid.visible: page.category !== "songs"`.
    pub const fn is_collection_grid(self) -> bool {
        matches!(self, Self::Playlists | Self::Albums)
    }
}

/// Collection item kind distinguishing playlists from albums even if a provider
/// reuses the same numeric/string ID across both domains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CollectionKind {
    Playlist,
    Album,
}

impl CollectionKind {
    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::Album => "album",
        }
    }
}

/// Structured query key replacing QML's colon-concatenated `datasetKey`
/// (`SearchPage.qml:25`) so values containing `:` can never collide.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CollectionDatasetKey {
    pub query: String,
    pub platform: ProviderId,
    pub category: CollectionCategory,
    pub page: u32,
}

impl Default for CollectionDatasetKey {
    fn default() -> Self {
        Self {
            query: String::new(),
            platform: ProviderId::new(PROVIDER_KW),
            category: CollectionCategory::Playlists,
            page: 1,
        }
    }
}

impl CollectionDatasetKey {
    pub fn new(
        query: impl Into<String>,
        platform: ProviderId,
        category: CollectionCategory,
        page: u32,
    ) -> Self {
        Self {
            query: query.into(),
            platform,
            category,
            page: page.max(1),
        }
    }

    /// Matches `SearchPage.qml:19`: `query.trim().length > 0`.
    pub fn has_online_query(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Matches `SearchPage.qml:103`: `category !== "songs"`.
    pub const fn is_grid_visible(&self) -> bool {
        self.category.is_collection_grid()
    }
}

/// Full dataset identity including the host-assigned monotonic `generation`.
/// Scroll restoration and click activations must match this identity exactly.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct CollectionDatasetId {
    pub key: CollectionDatasetKey,
    pub generation: u64,
}

impl CollectionDatasetId {
    pub fn new(key: CollectionDatasetKey, generation: u64) -> Self {
        Self { key, generation }
    }

    #[inline]
    pub fn has_online_query(&self) -> bool {
        self.key.has_online_query()
    }

    #[inline]
    pub const fn is_grid_visible(&self) -> bool {
        self.key.is_grid_visible()
    }
}

/// Stable collection item identity (`provider + kind + id`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CollectionItemId {
    pub provider: ProviderId,
    pub kind: CollectionKind,
    pub id: String,
}

impl CollectionItemId {
    pub fn new(provider: ProviderId, kind: CollectionKind, id: impl Into<String>) -> Self {
        Self {
            provider,
            kind,
            id: id.into(),
        }
    }

    /// Bijective length-prefixed key safe for GPUI `ElementId`s (never collides
    /// on delimiters like `:` or `|`, nor on identical titles/subtitles).
    pub fn canonical_element_key(&self, occurrence: usize) -> String {
        let p = self.provider.as_str();
        let k = self.kind.id_str();
        format!(
            "lf-col|{}:{p}|{k}|{}:{}|#{occurrence}",
            p.len(),
            self.id.len(),
            self.id
        )
    }
}

// ---------------------------------------------------------------------------
// Snapshot data injected by Host
// ---------------------------------------------------------------------------

/// Opaque host-authorized artwork handle for one collection card.
/// The grid never fetches URLs, parses local paths, or copies image data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionArtwork {
    pub resource_key: String,
    /// `0` defaults to `ArtworkTile.qml:11` (`320`, scaled by DPR).
    pub source_pixel_size: u32,
}

impl CollectionArtwork {
    pub fn new(resource_key: impl Into<String>) -> Self {
        Self {
            resource_key: resource_key.into(),
            source_pixel_size: 0,
        }
    }

    pub fn with_source_pixel_size(mut self, source_pixel_size: u32) -> Self {
        self.source_pixel_size = source_pixel_size;
        self
    }

    /// Returns the trimmed key if non-empty, otherwise `None` (renders placeholder).
    pub fn active_resource_key(&self) -> Option<&str> {
        let key = self.resource_key.trim();
        (!key.is_empty()).then_some(key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionItem {
    pub id: CollectionItemId,
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<CollectionArtwork>,
}

impl CollectionItem {
    pub fn new(
        id: CollectionItemId,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        artwork: Option<CollectionArtwork>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            subtitle: subtitle.into(),
            artwork,
        }
    }

    pub fn active_artwork_key(&self) -> Option<&str> {
        self.artwork
            .as_ref()
            .and_then(CollectionArtwork::active_resource_key)
    }
}

/// Language setting matching ListenFree's original Chinese/English strings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectionLocale {
    #[default]
    Chinese,
    English,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollectionTheme {
    pub dark_mode: bool,
    pub canvas_dark: bool,
}

impl CollectionTheme {
    pub const fn palette(self) -> CollectionPalette {
        CollectionPalette::for_theme(self.dark_mode, self.canvas_dark)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionMotion {
    pub motion_enabled: bool,
    pub bright_style: bool,
    pub reduced_motion: bool,
}

impl Default for CollectionMotion {
    fn default() -> Self {
        Self {
            motion_enabled: true,
            bright_style: false,
            reduced_motion: false,
        }
    }
}

impl CollectionMotion {
    #[inline]
    pub const fn active(self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }
}

/// Optional host-supplied page viewport override (if `None`, GPUI layout bounds apply).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollectionViewport {
    pub width: f32,
    pub height: f32,
    pub device_pixel_ratio: f32,
}

impl Default for CollectionViewport {
    fn default() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            device_pixel_ratio: 1.0,
        }
    }
}

/// Immutable host-injected state snapshot shared via `Arc`.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionResultsSnapshot {
    pub dataset: CollectionDatasetId,
    pub results: Arc<[CollectionItem]>,
    pub viewport: Option<CollectionViewport>,
    pub busy: bool,
    /// Host-sanitized error message. Empty/whitespace strings behave as `None`.
    pub sanitized_error: Option<String>,
    pub locale: CollectionLocale,
    pub theme: CollectionTheme,
    pub motion: CollectionMotion,
    /// Matches `ScrollPosition.qml:13` (`list.rememberScrollPosition`, default `true`).
    pub remember_scroll_position: bool,
    /// Height reserved for the host-injected pagination footer (`#78` = `166.0`).
    /// Ignored when footer visibility rules hide the footer (`!grid_visible || !has_online_query`).
    pub footer_height: f32,
}

impl Default for CollectionResultsSnapshot {
    fn default() -> Self {
        Self {
            dataset: CollectionDatasetId::default(),
            results: Arc::from([]),
            viewport: None,
            busy: false,
            sanitized_error: None,
            locale: CollectionLocale::default(),
            theme: CollectionTheme::default(),
            motion: CollectionMotion::default(),
            remember_scroll_position: true,
            footer_height: layout::FOOTER_TOTAL_HEIGHT,
        }
    }
}

/// Strips unsafe ASCII control characters (keeping valid printable Unicode and
/// collapsing `\r`/`\n`/`\t` to single spaces) for single-line text display.
pub fn sanitize_single_line_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\r' | '\n' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Normalizes a host-sanitized error string; blank values collapse to `None`.
pub fn normalize_sanitized_error(raw: Option<&str>) -> Option<String> {
    let cleaned = sanitize_single_line_text(raw?);
    (!cleaned.trim().is_empty()).then_some(cleaned)
}

/// Exact empty-state copy matching `SearchPage.qml:185-198` and `en_US.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyStateCopy {
    pub primary: String,
    pub secondary: &'static str,
    pub uses_error: bool,
}

/// Resolves empty-state copy when visible, or `None` if hidden.
pub fn resolve_empty_state(snapshot: &CollectionResultsSnapshot) -> Option<EmptyStateCopy> {
    if !snapshot.dataset.is_grid_visible()
        || !snapshot.dataset.has_online_query()
        || !snapshot.results.is_empty()
        || snapshot.busy
    {
        return None;
    }

    let (primary, uses_error) = match normalize_sanitized_error(snapshot.sanitized_error.as_deref())
    {
        Some(err) => (err, true),
        None => {
            let query = sanitize_single_line_text(&snapshot.dataset.key.query);
            let msg = match snapshot.locale {
                CollectionLocale::Chinese => {
                    format!("{TEXT_EMPTY_PREFIX_ZH}{query}{TEXT_EMPTY_SUFFIX_ZH}")
                }
                CollectionLocale::English => {
                    format!("{TEXT_EMPTY_PREFIX_EN}{query}{TEXT_EMPTY_SUFFIX_EN}")
                }
            };
            (msg, false)
        }
    };

    let secondary = match snapshot.locale {
        CollectionLocale::Chinese => TEXT_EMPTY_HINT_ZH,
        CollectionLocale::English => TEXT_EMPTY_HINT_EN,
    };

    Some(EmptyStateCopy {
        primary,
        secondary,
        uses_error,
    })
}

// ---------------------------------------------------------------------------
// Events & scroll restoration state
// ---------------------------------------------------------------------------

/// Event emitted upward to the host when a user activates a collection card.
/// The widget never opens details or modifies playback queues itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionResultsEvent {
    CollectionActivated {
        item_id: CollectionItemId,
        dataset_generation: u64,
    },
}

/// Dataset-scoped scroll state returned to and accepted from the host.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionScrollState {
    pub dataset: CollectionDatasetId,
    pub scroll_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PendingScrollMode {
    /// `ScrollPosition.qml:15-19`: restore only once content exceeds viewport.
    Persisted,
    /// `ScrollPosition.qml:27-33`: navigation restore (clamps directly once laid out).
    Navigation,
}

#[derive(Clone, Debug, PartialEq)]
struct PendingScrollRestore {
    state: CollectionScrollState,
    mode: PendingScrollMode,
}

/// Disambiguated slot metadata indexed alongside `snapshot.results` so duplicate
/// host IDs cannot collide as GPUI `ElementId`s while preserving item order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedItemMeta {
    pub element_key: String,
    pub occurrence: usize,
}

fn build_item_meta(
    results: &[CollectionItem],
) -> (Vec<IndexedItemMeta>, HashSet<CollectionItemId>) {
    let mut counts: HashMap<&CollectionItemId, usize> = HashMap::with_capacity(results.len());
    let mut meta = Vec::with_capacity(results.len());
    let mut present = HashSet::with_capacity(results.len());
    for item in results {
        let occ = counts.entry(&item.id).or_insert(0);
        let occurrence = *occ;
        *occ += 1;
        meta.push(IndexedItemMeta {
            element_key: item.id.canonical_element_key(occurrence),
            occurrence,
        });
        present.insert(item.id.clone());
    }
    (meta, present)
}

/// Complete pure state machine backing `ListenFreeCollectionResults`.
pub struct CollectionResultsModel {
    snapshot: Arc<CollectionResultsSnapshot>,
    item_meta: Vec<IndexedItemMeta>,
    present_ids: HashSet<CollectionItemId>,
    scroll_y: f32,
    pending_restore: Option<PendingScrollRestore>,
    scroll_revision: u64,
    animators: HashMap<CollectionItemId, TileScaleAnimator>,
}

impl CollectionResultsModel {
    pub fn new(snapshot: Arc<CollectionResultsSnapshot>) -> Self {
        let (item_meta, present_ids) = build_item_meta(&snapshot.results);
        Self {
            snapshot,
            item_meta,
            present_ids,
            scroll_y: 0.0,
            pending_restore: None,
            scroll_revision: 0,
            animators: HashMap::new(),
        }
    }

    #[inline]
    pub fn snapshot(&self) -> &Arc<CollectionResultsSnapshot> {
        &self.snapshot
    }

    #[inline]
    pub fn dataset(&self) -> &CollectionDatasetId {
        &self.snapshot.dataset
    }

    #[inline]
    pub fn is_grid_visible(&self) -> bool {
        self.snapshot.dataset.is_grid_visible()
    }

    #[inline]
    pub fn has_online_query(&self) -> bool {
        self.snapshot.dataset.has_online_query()
    }

    /// Matches `SearchPage.qml:105`: `visible && page.hasOnlineQuery ? paginationFooter : null`.
    #[inline]
    pub fn should_show_footer(&self) -> bool {
        self.is_grid_visible() && self.has_online_query()
    }

    /// Effective reserved footer height considering `should_show_footer()`.
    pub fn effective_footer_height(&self, injected_footer_height: f32) -> f32 {
        if self.should_show_footer() {
            layout::finite_non_negative(injected_footer_height)
        } else {
            0.0
        }
    }

    pub fn empty_state(&self) -> Option<EmptyStateCopy> {
        resolve_empty_state(&self.snapshot)
    }

    pub fn should_show_empty_state(&self) -> bool {
        self.empty_state().is_some()
    }

    #[inline]
    pub fn palette(&self) -> CollectionPalette {
        self.snapshot.theme.palette()
    }

    #[inline]
    pub fn item_meta(&self, index: usize) -> Option<&IndexedItemMeta> {
        self.item_meta.get(index)
    }

    #[inline]
    pub fn contains_item(&self, item_id: &CollectionItemId) -> bool {
        self.present_ids.contains(item_id)
    }

    #[inline]
    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    #[inline]
    pub fn scroll_revision(&self) -> u64 {
        self.scroll_revision
    }

    #[inline]
    pub fn has_pending_restore(&self) -> bool {
        self.pending_restore.is_some()
    }

    #[inline]
    pub fn active_animator_count(&self) -> usize {
        self.animators.len()
    }

    #[inline]
    pub fn is_animating(&self) -> bool {
        self.animators.values().any(TileScaleAnimator::is_animating)
    }

    /// Returns the currently rendered scale for `item_id` (`1.0` when idle/absent).
    pub fn tile_scale(&self, item_id: &CollectionItemId) -> f32 {
        self.animators
            .get(item_id)
            .map(TileScaleAnimator::scale)
            .unwrap_or(layout::SCALE_REST)
    }

    /// Replaces the host snapshot. Resets scroll and clears transient tile motion
    /// whenever `dataset.key` OR `dataset.generation` changes (`SearchPage.qml:38`).
    /// Preserves scroll position and matching pending restore when only busy/results/
    /// error/theme/locale/motion/viewport update within the exact same dataset identity.
    pub fn sync_snapshot(&mut self, next: Arc<CollectionResultsSnapshot>) -> bool {
        let dataset_changed = self.snapshot.dataset != next.dataset;
        let remember_disabled =
            self.snapshot.remember_scroll_position && !next.remember_scroll_position;
        let results_changed = !Arc::ptr_eq(&self.snapshot.results, &next.results);

        if results_changed {
            let (meta, present) = build_item_meta(&next.results);
            self.item_meta = meta;
            self.present_ids = present;
        }

        let mut scroll_reset = false;
        if dataset_changed {
            self.scroll_y = 0.0;
            self.pending_restore = None;
            self.animators.clear();
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            scroll_reset = true;
        } else {
            if results_changed {
                let present = &self.present_ids;
                self.animators.retain(|id, _| present.contains(id));
            }
            if remember_disabled {
                // `ScrollPosition.qml:35-37`: disabling scroll memory jumps back to top.
                self.scroll_y = 0.0;
                self.pending_restore = None;
                self.scroll_revision = self.scroll_revision.wrapping_add(1);
                scroll_reset = true;
            }
            if !next.motion.active() {
                for anim in self.animators.values_mut() {
                    let target = anim.target();
                    anim.snap(target);
                }
                self.animators.retain(|_, anim| !anim.can_prune());
            }
        }

        self.snapshot = next;
        scroll_reset
    }

    /// Exports the current dataset-scoped scroll state for host navigation/cache storage.
    pub fn save_scroll_state(&self) -> CollectionScrollState {
        CollectionScrollState {
            dataset: self.snapshot.dataset.clone(),
            scroll_y: self.scroll_y,
        }
    }

    /// Queues a persisted scroll restore (`ScrollPosition.qml:15-19`).
    /// Returns `false` and ignores the request if the dataset identity is stale
    /// or `remember_scroll_position` is disabled.
    pub fn queue_persisted_scroll_restore(&mut self, saved: &CollectionScrollState) -> bool {
        if saved.dataset != self.snapshot.dataset {
            return false;
        }
        if !self.snapshot.remember_scroll_position {
            self.scroll_y = 0.0;
            self.pending_restore = None;
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
            return false;
        }
        let target = layout::finite_non_negative(saved.scroll_y);
        self.pending_restore = Some(PendingScrollRestore {
            state: CollectionScrollState {
                dataset: saved.dataset.clone(),
                scroll_y: target,
            },
            mode: PendingScrollMode::Persisted,
        });
        self.scroll_revision = self.scroll_revision.wrapping_add(1);
        true
    }

    /// Queues a navigation scroll restore (`ScrollPosition.qml:27-33`).
    /// Returns `false` if `saved.dataset` does not match the active dataset.
    pub fn queue_navigation_scroll_restore(&mut self, saved: &CollectionScrollState) -> bool {
        if saved.dataset != self.snapshot.dataset {
            return false;
        }
        let target = layout::finite_non_negative(saved.scroll_y);
        self.pending_restore = Some(PendingScrollRestore {
            state: CollectionScrollState {
                dataset: saved.dataset.clone(),
                scroll_y: target,
            },
            mode: PendingScrollMode::Navigation,
        });
        self.scroll_revision = self.scroll_revision.wrapping_add(1);
        true
    }

    /// Resolves scroll offset for a concrete layout (`grid_width`, `grid_height`).
    /// Called during `Element::prepaint` and in standalone unit tests.
    ///
    /// Returns the authoritative `scroll_y` to apply to the scroll handle.
    pub fn resolve_scroll_for_viewport(
        &mut self,
        grid_layout: &CollectionGridLayout,
        footer_height: f32,
        user_scroll_y: f32,
        force_apply_revision: bool,
    ) -> f32 {
        let gh = layout::finite_non_negative(grid_layout.grid_height);
        let eff_footer = self.effective_footer_height(footer_height);
        let content_h =
            layout::total_content_height(self.snapshot.results.len(), grid_layout, eff_footer);

        // Defer pending restore decisions until the viewport actually has height.
        if gh <= 0.0 {
            return self.scroll_y;
        }

        if let Some(pending) = self.pending_restore.clone() {
            if pending.state.dataset != self.snapshot.dataset {
                self.pending_restore = None;
            } else {
                // `ScrollPosition.qml:46`: real user scrolling cancels a pending restore.
                let user_moved = !force_apply_revision
                    && (layout::finite_non_negative(user_scroll_y) - self.scroll_y).abs() > 0.01;
                if user_moved {
                    self.pending_restore = None;
                } else {
                    match pending.mode {
                        PendingScrollMode::Persisted => {
                            if content_h > gh {
                                let clamped = layout::clamp_scroll_offset(
                                    pending.state.scroll_y,
                                    content_h,
                                    gh,
                                );
                                self.scroll_y = clamped;
                                self.pending_restore = None;
                                return clamped;
                            } else if !self.snapshot.busy {
                                self.scroll_y = 0.0;
                                self.pending_restore = None;
                                return 0.0;
                            } else {
                                // Still loading matching dataset; keep pending until results arrive.
                                self.scroll_y = 0.0;
                                return 0.0;
                            }
                        }
                        PendingScrollMode::Navigation => {
                            if self.snapshot.busy && self.snapshot.results.is_empty() {
                                self.scroll_y = 0.0;
                                return 0.0;
                            }
                            let clamped =
                                layout::clamp_scroll_offset(pending.state.scroll_y, content_h, gh);
                            self.scroll_y = clamped;
                            self.pending_restore = None;
                            return clamped;
                        }
                    }
                }
            }
        }

        let base = if force_apply_revision {
            self.scroll_y
        } else {
            user_scroll_y
        };
        let clamped = layout::clamp_scroll_offset(base, content_h, gh);
        self.scroll_y = clamped;
        clamped
    }

    /// Updates pointer interaction state for a single item keyed by its stable ID.
    /// Returns `true` if the state changed (caller should notify UI).
    pub fn set_tile_pointer(
        &mut self,
        item_id: &CollectionItemId,
        hovered: Option<bool>,
        pressed: Option<bool>,
        now_ms: f64,
    ) -> bool {
        if !self.present_ids.contains(item_id) || !self.is_grid_visible() {
            return false;
        }
        let motion = self.snapshot.motion;
        let current_ptr = self
            .animators
            .get(item_id)
            .map(TileScaleAnimator::pointer)
            .unwrap_or_default();

        let next_hovered = hovered.unwrap_or(current_ptr.hovered);
        let next_pressed = if !next_hovered {
            false
        } else {
            pressed.unwrap_or(current_ptr.pressed)
        };
        let next_ptr = TileInteractionState {
            hovered: next_hovered,
            pressed: next_pressed,
        };
        if next_ptr == current_ptr {
            return false;
        }

        let anim = self.animators.entry(item_id.clone()).or_default();
        anim.set_pointer(
            next_ptr,
            now_ms,
            motion.motion_enabled,
            motion.bright_style,
            motion.reduced_motion,
        );
        if anim.can_prune() {
            self.animators.remove(item_id);
        }
        true
    }

    /// Advances all active tile scale transitions and prunes settled idle entries.
    /// Returns `true` ONLY while at least one transition still needs another frame.
    pub fn advance_animations(&mut self, now_ms: f64) -> bool {
        if self.animators.is_empty() {
            return false;
        }
        let motion = self.snapshot.motion;
        let mut still_animating = false;
        self.animators.retain(|_, anim| {
            let (_, active) = anim.advance(now_ms, motion.motion_enabled, motion.reduced_motion);
            still_animating |= active;
            !anim.can_prune()
        });
        still_animating
    }

    /// Validates a click activation against both the exact dataset identity
    /// (key + generation) and active result membership, preventing stale clicks
    /// emitted across dataset switches or in-flight animations.
    pub fn resolve_activation(
        &self,
        item_id: &CollectionItemId,
        expected_dataset: &CollectionDatasetId,
    ) -> Option<CollectionResultsEvent> {
        if !self.is_grid_visible()
            || expected_dataset != &self.snapshot.dataset
            || !self.present_ids.contains(item_id)
        {
            return None;
        }
        Some(CollectionResultsEvent::CollectionActivated {
            item_id: item_id.clone(),
            dataset_generation: expected_dataset.generation,
        })
    }
}
