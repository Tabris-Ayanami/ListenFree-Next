//! Controlled state, tile-culling model, animation driver, and event contract
//! for ListenFree's original `AlbumMosaicPage.qml` + `album_mosaic_model.h`.
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::layout::{
    self, ANIMATION_BASE_MS, CellRegion, MosaicLocale, MosaicTrackCommand, RectF32, RectF64,
    TILES_PER_CHUNK,
};

// ---------------------------------------------------------------------------
// Host-supplied data snapshots (strictly keyed by stable ID + generation)
// ---------------------------------------------------------------------------

/// One real album entry supplied by the host library snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MosaicAlbumItem {
    /// Stable SQLite/library album ID. Never grouped by title/artist string.
    pub album_id: i64,
    pub title: String,
    pub artist: String,
    /// Optional cover URI (`!db://...`, `!bundled:...`, `file://...`, or local path).
    /// Network `http(s)://` URIs are ignored by this non-networking local component.
    pub cover_uri: Option<String>,
    /// When `false`, skips cover lookup and renders only the placeholder backing.
    pub request_artwork: bool,
}

/// Filtered album snapshot injected by the host (`Arc<[MosaicAlbumItem]>` + `generation`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MosaicSnapshot {
    pub generation: u64,
    pub filter_text: String,
    pub albums: Arc<[MosaicAlbumItem]>,
}

impl MosaicSnapshot {
    pub fn empty(generation: u64) -> Self {
        Self {
            generation,
            filter_text: String::new(),
            albums: Arc::from([]),
        }
    }
}

/// One real track row belonging to the currently selected album.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MosaicTrackItem {
    pub track_id: i64,
    pub album_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    /// Optional preformatted duration string matching `SongRow.qml:131`.
    pub duration_text: Option<String>,
    pub local_path: Option<String>,
    pub source: String,
    pub is_radio: bool,
    pub liked: bool,
    pub is_current: bool,
    pub available: bool,
}

impl MosaicTrackItem {
    pub fn is_local(&self) -> bool {
        layout::is_local_track(self.local_path.as_deref(), &self.source)
    }

    pub fn formatted_duration(&self) -> String {
        if let Some(text) = &self.duration_text
            && !text.is_empty()
        {
            return text.clone();
        }
        layout::format_duration_ms(self.duration_ms)
    }
}

/// Tracks snapshot for the selected album, bound to `album_id`, `generation`,
/// and the unique per-selection `request_token` so stale async responses from
/// an earlier selection, A->B->A switch, or filter refresh can never leak in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MosaicTrackSnapshot {
    pub generation: u64,
    pub album_id: i64,
    pub request_token: u64,
    pub tracks: Arc<[MosaicTrackItem]>,
}

/// Display, motion, and locale preferences injected by the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MosaicConfig {
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub sidebar_width: f64,
    pub dark_mode: bool,
    pub locale: MosaicLocale,
    pub motion_enabled: bool,
    pub bright_motion_style: bool,
    pub reduced_motion: bool,
    pub playlist_mode: bool,
    pub show_download: bool,
}

impl Default for MosaicConfig {
    fn default() -> Self {
        Self {
            viewport_width: 1000.0,
            viewport_height: 700.0,
            sidebar_width: 212.0,
            dark_mode: false,
            locale: MosaicLocale::ZhCn,
            motion_enabled: true,
            bright_motion_style: false,
            reduced_motion: false,
            playlist_mode: false,
            show_download: true,
        }
    }
}

impl MosaicConfig {
    pub fn motion_active(self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }
}

// ---------------------------------------------------------------------------
// Events emitted upward to the host (database & playback stay host-owned)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum MosaicEvent {
    /// Emitted when an album tile becomes active or requires a fresh reload
    /// after a snapshot `generation` change. Hosts must echo `request_token`
    /// back in [`MosaicTrackSnapshot`].
    AlbumSelected {
        album_id: i64,
        tile_key: String,
        generation: u64,
        request_token: u64,
    },
    /// Emitted once an album selection finishes closing or is invalidated.
    SelectionCleared { previous_album_id: i64 },
    /// Emitted whenever camera pan coordinates change via drag, wheel, filter reset, or centering.
    CameraChanged { pan_x: f64, pan_y: f64 },
    /// Emitted by the detail header Play All button with stable track IDs in visible order.
    PlayAllRequested {
        album_id: i64,
        track_ids: Vec<i64>,
        generation: u64,
        request_token: u64,
    },
    /// Emitted on row double-click or play button click.
    TrackActivated {
        album_id: i64,
        track_id: i64,
        row_index: usize,
        context_track_ids: Vec<i64>,
        generation: u64,
        request_token: u64,
    },
    /// Emitted from `SongRow` hover actions or `SongContextMenu` entries.
    TrackCommandRequested {
        command: MosaicTrackCommand,
        album_id: i64,
        track_id: i64,
        row_index: usize,
        context_track_ids: Vec<i64>,
        generation: u64,
        request_token: u64,
    },
}

// ---------------------------------------------------------------------------
// Animation driver (`f64`, zero idle frames, OutCubic / custom Bezier)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasingKind {
    Linear,
    OutCubic,
    RoundButtonBezier,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueAnimator {
    value: f64,
    from: f64,
    to: f64,
    start_ms: f64,
    duration_ms: f64,
    easing: EasingKind,
    active: bool,
}

impl ValueAnimator {
    pub const fn new(initial: f64, easing: EasingKind) -> Self {
        Self {
            value: initial,
            from: initial,
            to: initial,
            start_ms: 0.0,
            duration_ms: 0.0,
            easing,
            active: false,
        }
    }

    pub const fn value(&self) -> f64 {
        self.value
    }

    pub const fn target(&self) -> f64 {
        self.to
    }

    pub const fn is_animating(&self) -> bool {
        self.active
    }

    pub fn snap(&mut self, value: f64) {
        self.value = value;
        self.from = value;
        self.to = value;
        self.duration_ms = 0.0;
        self.active = false;
    }

    /// Starts or redirects the transition toward `target`. Returns `true` when
    /// motion snapped immediately to `target`.
    pub fn animate_to(
        &mut self,
        target: f64,
        now_ms: f64,
        base_ms: f32,
        motion_enabled: bool,
        bright_motion_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let effective = layout::effective_duration_ms(
            base_ms,
            motion_enabled,
            bright_motion_style,
            reduced_motion,
        );
        if effective <= 0.0 || !target.is_finite() || (self.value - target).abs() <= f64::EPSILON {
            self.snap(target);
            return true;
        }
        self.from = self.value;
        self.to = target;
        self.start_ms = if now_ms.is_finite() { now_ms } else { 0.0 };
        self.duration_ms = effective as f64;
        self.active = true;
        false
    }

    /// Advances the animator to `now_ms`. Returns `(current_value, finished_this_tick)`.
    pub fn advance(&mut self, now_ms: f64) -> (f64, bool) {
        if !self.active {
            return (self.value, false);
        }
        if !now_ms.is_finite() || self.duration_ms <= 0.0 {
            self.snap(self.to);
            return (self.value, true);
        }
        let t = ((now_ms - self.start_ms) / self.duration_ms).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.snap(self.to);
            return (self.value, true);
        }
        let eased = match self.easing {
            EasingKind::Linear => t,
            EasingKind::OutCubic => layout::ease_out_cubic(t),
            EasingKind::RoundButtonBezier => layout::ease_round_button_scale(t),
        };
        self.value = self.from + (self.to - self.from) * eased;
        (self.value, false)
    }
}

// ---------------------------------------------------------------------------
// Tile culling model (`album_mosaic_model.h`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MosaicTile {
    pub key: String,
    pub chunk_x: i64,
    pub chunk_y: i64,
    pub slot: usize,
    pub world_rect: RectF64,
    pub album_index: usize,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MosaicTileDiff {
    pub rebuilt: bool,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub retained: usize,
}

/// Pure Rust port of `AlbumMosaicModel` retaining only visible tiles plus a
/// one-cell guard band and at most one pinned expanded chunk.
#[derive(Clone, Debug, Default)]
pub struct MosaicTileModel {
    album_count: usize,
    generation: u64,
    region: Option<CellRegion>,
    expanded_chunk: Option<(i64, i64)>,
    tiles: Vec<MosaicTile>,
}

impl MosaicTileModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tiles(&self) -> &[MosaicTile] {
        &self.tiles
    }

    pub fn tile_by_key(&self, key: &str) -> Option<&MosaicTile> {
        self.tiles.iter().find(|t| t.key == key)
    }

    pub fn album_count(&self) -> usize {
        self.album_count
    }

    pub fn clear(&mut self) -> MosaicTileDiff {
        let removed: Vec<String> = self.tiles.drain(..).map(|t| t.key).collect();
        self.region = None;
        self.expanded_chunk = None;
        MosaicTileDiff {
            rebuilt: !removed.is_empty(),
            added: Vec::new(),
            removed,
            retained: 0,
        }
    }

    /// Reconciles active tiles against `(album_count, generation, viewport, expanded_tile)`.
    /// Returns without touching `tiles` when the guard-band cell region, album count,
    /// generation, and pinned expanded chunk are unchanged.
    pub fn update(
        &mut self,
        album_count: usize,
        generation: u64,
        viewport: RectF64,
        expanded_tile: Option<RectF64>,
    ) -> MosaicTileDiff {
        if album_count == 0 || viewport.is_empty() {
            let count_changed = self.album_count != album_count || self.generation != generation;
            self.album_count = album_count;
            self.generation = generation;
            let mut diff = self.clear();
            diff.rebuilt |= count_changed;
            return diff;
        }

        let Some(region) = CellRegion::from_viewport(viewport) else {
            self.album_count = album_count;
            self.generation = generation;
            return self.clear();
        };

        let expanded_chunk = expanded_tile
            .filter(|r| !r.is_empty())
            .and_then(|r| layout::chunk_coords_for_point(r.x, r.y));

        if self.album_count == album_count
            && self.generation == generation
            && self.region == Some(region)
            && self.expanded_chunk == expanded_chunk
        {
            return MosaicTileDiff {
                rebuilt: false,
                added: Vec::new(),
                removed: Vec::new(),
                retained: self.tiles.len(),
            };
        }

        let reset_indices = self.album_count != album_count || self.generation != generation;
        self.album_count = album_count;
        self.generation = generation;
        self.region = Some(region);
        self.expanded_chunk = expanded_chunk;

        let guard = region.guard_rect();
        let (chunk_min_x, chunk_min_y, chunk_max_x, chunk_max_y) = region.chunk_bounds();

        let mut chunks: Vec<(i64, i64)> = Vec::new();
        let mut chunk_set: HashSet<(i64, i64)> = HashSet::new();
        // Guard against pathological overflow if bounds ever collapse or explode.
        let count_x = (chunk_max_x as i128 - chunk_min_x as i128 + 1).max(0);
        let count_y = (chunk_max_y as i128 - chunk_min_y as i128 + 1).max(0);
        if count_x <= 256 && count_y <= 256 {
            for cy in chunk_min_y..=chunk_max_y {
                for cx in chunk_min_x..=chunk_max_x {
                    if chunk_set.insert((cx, cy)) {
                        chunks.push((cx, cy));
                    }
                }
            }
        }
        if let Some(ec) = expanded_chunk
            && chunk_set.insert(ec)
        {
            chunks.push(ec);
        }

        let mut wanted_vec: Vec<MosaicTile> = Vec::new();
        let mut wanted_map: HashMap<String, usize> = HashMap::new();
        for (cx, cy) in chunks {
            let pinned = expanded_chunk == Some((cx, cy));
            for slot in 0..TILES_PER_CHUNK {
                let rect = layout::tile_world_rect(cx, cy, slot);
                if !pinned && !rect.intersects(guard) {
                    continue;
                }
                let key = layout::tile_key(cx, cy, slot);
                let album_index = layout::mosaic_album_index(cx, cy, slot, album_count);
                let idx = wanted_vec.len();
                wanted_map.insert(key.clone(), idx);
                wanted_vec.push(MosaicTile {
                    key,
                    chunk_x: cx,
                    chunk_y: cy,
                    slot,
                    world_rect: rect,
                    album_index,
                    pinned,
                });
            }
        }

        // Preserve retained tile ordering and element identities, matching
        // `album_mosaic_model.h:106-113`.
        let mut next_tiles = Vec::with_capacity(wanted_vec.len());
        let mut retained_keys: HashSet<String> = HashSet::new();
        let mut pushed_keys: HashSet<String> = HashSet::with_capacity(wanted_vec.len());
        let mut removed = Vec::new();
        let mut added = Vec::new();

        for existing in self.tiles.drain(..) {
            if let Some(&new_idx) = wanted_map.get(&existing.key) {
                let updated = &wanted_vec[new_idx];
                if reset_indices && existing.album_index != updated.album_index {
                    removed.push(existing.key.clone());
                    added.push(updated.key.clone());
                } else {
                    retained_keys.insert(existing.key.clone());
                }
                pushed_keys.insert(updated.key.clone());
                next_tiles.push(updated.clone());
            } else {
                removed.push(existing.key);
            }
        }

        for tile in wanted_vec {
            if pushed_keys.insert(tile.key.clone()) {
                added.push(tile.key.clone());
                next_tiles.push(tile);
            }
        }

        let retained = retained_keys.len();
        self.tiles = next_tiles;
        MosaicTileDiff {
            rebuilt: true,
            added,
            removed,
            retained,
        }
    }
}

// ---------------------------------------------------------------------------
// Projected tile snapshot for rendering / layout assertions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedTile {
    pub key: String,
    pub chunk_x: i64,
    pub chunk_y: i64,
    pub slot: usize,
    pub album_index: usize,
    pub world_rect: RectF64,
    pub target_world_rect: RectF64,
    pub screen_rect: RectF32,
    pub is_selected: bool,
    pub label_opacity: f32,
    pub label_visible: bool,
    pub pinned: bool,
}

// ---------------------------------------------------------------------------
// Selection, pending queue, drag & context menu state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MosaicSelection {
    pub album_id: i64,
    pub tile_key: String,
    pub base_rect: RectF64,
    pub album_index: usize,
    pub request_token: u64,
}

/// Stable tile identity captured at render time so a click delivered after a
/// snapshot update cannot open a different album occupying the same slot key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MosaicTileBinding {
    pub tile_key: String,
    pub album_id: i64,
    pub generation: u64,
}

/// Stable track identity captured at render time so pointer/menu callbacks
/// never silently target a different track after reordering or snapshot refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MosaicTrackBinding {
    pub album_id: i64,
    pub track_id: i64,
    pub generation: u64,
    pub request_token: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct PendingSelection {
    album_id: i64,
    tile_key: String,
    base_rect: RectF64,
    album_index: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MosaicDragState {
    down_pos: Option<(f64, f64)>,
    start_pan: (f64, f64),
    pub dragging: bool,
    suppress_next_click: bool,
}

impl MosaicDragState {
    pub const fn is_active(&self) -> bool {
        self.dragging
    }

    pub const fn has_pointer_down(&self) -> bool {
        self.down_pos.is_some()
    }

    pub fn begin_press(&mut self, x: f64, y: f64, pan_x: f64, pan_y: f64) {
        self.suppress_next_click = false;
        self.dragging = false;
        self.down_pos = Some((x, y));
        self.start_pan = (pan_x, pan_y);
    }

    /// Updates drag candidate; returns `Some((new_pan_x, new_pan_y, just_activated))`
    /// once the drag threshold has been crossed.
    pub fn update_move(&mut self, x: f64, y: f64) -> Option<(f64, f64, bool)> {
        let (dx0, dy0) = self.down_pos?;
        let dx = x - dx0;
        let dy = y - dy0;
        let mut just_activated = false;
        if !self.dragging {
            if !layout::exceeds_drag_threshold(dx, dy) {
                return None;
            }
            self.dragging = true;
            just_activated = true;
        }
        Some((self.start_pan.0 - dx, self.start_pan.1 - dy, just_activated))
    }

    pub fn end_press(&mut self) -> bool {
        let was_dragging = self.dragging;
        self.down_pos = None;
        self.dragging = false;
        self.suppress_next_click = was_dragging;
        was_dragging
    }

    pub fn cancel(&mut self) {
        self.down_pos = None;
        self.dragging = false;
        self.suppress_next_click = false;
    }

    pub fn take_click_suppression(&mut self) -> bool {
        let suppressed = self.suppress_next_click;
        self.suppress_next_click = false;
        suppressed
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MosaicContextMenuState {
    pub track_id: i64,
    pub album_id: i64,
    pub generation: u64,
    pub request_token: u64,
    pub row_index: usize,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub is_local: bool,
    pub is_radio: bool,
}

/// Original ContextMenu.qml popup opacity: 120ms enter, 100ms exit,
/// both scaled by AppTheme.duration. A closing snapshot is visual only:
/// the live model has already dropped its command authority.
#[derive(Clone, Debug)]
pub struct MosaicMenuPresentation {
    menu: Option<MosaicContextMenuState>,
    interactive: bool,
    fade: ValueAnimator,
}
impl Default for MosaicMenuPresentation {
    fn default() -> Self {
        Self { menu: None, interactive: false, fade: ValueAnimator::new(0., EasingKind::Linear) }
    }
}
impl MosaicMenuPresentation {
    pub fn sample(&mut self, current: Option<&MosaicContextMenuState>, now_ms: f64, cfg: MosaicConfig) -> Option<(MosaicContextMenuState, f32, bool)> {
        self.fade.advance(now_ms);
        match current {
            Some(menu) if self.menu.as_ref() != Some(menu) => {
                self.menu = Some(menu.clone());
                self.interactive = true;
                self.fade.snap(0.);
                self.fade.animate_to(1., now_ms, 120., cfg.motion_enabled, cfg.bright_motion_style, cfg.reduced_motion);
            }
            Some(_) if !self.interactive => {
                self.interactive = true;
                self.fade.animate_to(1., now_ms, 120., cfg.motion_enabled, cfg.bright_motion_style, cfg.reduced_motion);
            }
            None if self.interactive => {
                self.interactive = false;
                self.fade.animate_to(0., now_ms, 100., cfg.motion_enabled, cfg.bright_motion_style, cfg.reduced_motion);
            }
            _ => {}
        }
        if !cfg.motion_active() { self.fade.snap(if self.interactive {1.} else {0.}); }
        if !self.interactive && !self.fade.is_animating() && self.fade.value() <= 0. {
            self.menu = None;
        }
        self.menu.clone().map(|menu| (menu, self.fade.value() as f32, self.interactive))
    }
    pub fn is_animating(&self) -> bool { self.fade.is_animating() }
}

/// Complete device-independent controller for `ListenFreeAlbumMosaic`.
#[derive(Clone, Debug)]
pub struct MosaicState {
    snapshot: MosaicSnapshot,
    config: MosaicConfig,
    pan_x: f64,
    pan_y: f64,
    camera_x: ValueAnimator,
    camera_y: ValueAnimator,
    expansion: ValueAnimator,
    tile_model: MosaicTileModel,
    selection: Option<MosaicSelection>,
    pending: Option<PendingSelection>,
    next_request_token: u64,
    selected_tracks: Arc<[MosaicTrackItem]>,
    selected_tracks_album_id: Option<i64>,
    selected_tracks_generation: Option<u64>,
    selected_tracks_request_token: Option<u64>,
    selected_track_id: Option<i64>,
    hovered_tile_key: Option<String>,
    details_hovered: bool,
    drag: MosaicDragState,
    context_menu: Option<MosaicContextMenuState>,
    tracks_scroll_reset_serial: u64,
    tracks_scroll_offset_y: f32,
}

impl MosaicState {
    pub fn new(
        snapshot: MosaicSnapshot,
        config: MosaicConfig,
        initial_pan_x: f64,
        initial_pan_y: f64,
    ) -> Self {
        let pan_x = if initial_pan_x.is_finite() {
            initial_pan_x
        } else {
            0.0
        };
        let pan_y = if initial_pan_y.is_finite() {
            initial_pan_y
        } else {
            0.0
        };
        let mut state = Self {
            snapshot,
            config,
            pan_x,
            pan_y,
            camera_x: ValueAnimator::new(pan_x, EasingKind::OutCubic),
            camera_y: ValueAnimator::new(pan_y, EasingKind::OutCubic),
            expansion: ValueAnimator::new(0.0, EasingKind::OutCubic),
            tile_model: MosaicTileModel::new(),
            selection: None,
            pending: None,
            next_request_token: 1,
            selected_tracks: Arc::from([]),
            selected_tracks_album_id: None,
            selected_tracks_generation: None,
            selected_tracks_request_token: None,
            selected_track_id: None,
            hovered_tile_key: None,
            details_hovered: false,
            drag: MosaicDragState::default(),
            context_menu: None,
            tracks_scroll_reset_serial: 0,
            tracks_scroll_offset_y: 0.0,
        };
        state.rebuild_tiles();
        state
    }

    pub fn snapshot(&self) -> &MosaicSnapshot {
        &self.snapshot
    }

    pub fn config(&self) -> MosaicConfig {
        self.config
    }

    pub fn pan(&self) -> (f64, f64) {
        (self.pan_x, self.pan_y)
    }

    pub fn expansion(&self) -> f64 {
        self.expansion.value()
    }

    pub fn selection(&self) -> Option<&MosaicSelection> {
        self.selection.as_ref()
    }

    /// O(1) lookup via the cached `selection.album_index`, verified against the
    /// stable `album_id` so large libraries never linearly scan per frame and a
    /// stale index never resolves a different album.
    pub fn selected_album(&self) -> Option<&MosaicAlbumItem> {
        let sel = self.selection.as_ref()?;
        self.snapshot
            .albums
            .get(sel.album_index)
            .filter(|a| a.album_id == sel.album_id)
    }

    pub fn selected_tracks(&self) -> &[MosaicTrackItem] {
        &self.selected_tracks
    }

    /// Returns `true` only when the loaded tracks snapshot matches the active
    /// selection's `album_id`, current `generation`, and `request_token`, and
    /// the detail overlay is not collapsing away.
    pub fn has_valid_tracks(&self) -> bool {
        self.valid_selection_for_tracks().is_some()
    }

    pub fn tile_binding(&self, tile_key: &str) -> Option<MosaicTileBinding> {
        let tile = self.tile_model.tile_by_key(tile_key)?;
        let album = self.snapshot.albums.get(tile.album_index)?;
        Some(MosaicTileBinding {
            tile_key: tile.key.clone(),
            album_id: album.album_id,
            generation: self.snapshot.generation,
        })
    }

    pub fn track_binding(&self, row_index: usize) -> Option<MosaicTrackBinding> {
        let sel = self.valid_selection_for_tracks()?;
        let track = self.selected_tracks.get(row_index)?;
        if track.album_id != sel.album_id {
            return None;
        }
        Some(MosaicTrackBinding {
            album_id: sel.album_id,
            track_id: track.track_id,
            generation: self.snapshot.generation,
            request_token: sel.request_token,
        })
    }

    pub fn selected_track_id(&self) -> Option<i64> {
        self.selected_track_id
    }

    pub fn hovered_tile_key(&self) -> Option<&str> {
        self.hovered_tile_key.as_deref()
    }

    pub fn details_hovered(&self) -> bool {
        self.details_hovered
    }

    pub fn context_menu(&self) -> Option<&MosaicContextMenuState> {
        self.context_menu.as_ref()
    }

    pub fn drag(&self) -> &MosaicDragState {
        &self.drag
    }

    pub fn tile_model(&self) -> &MosaicTileModel {
        &self.tile_model
    }

    pub fn tracks_scroll_reset_serial(&self) -> u64 {
        self.tracks_scroll_reset_serial
    }

    pub fn tracks_scroll_offset_y(&self) -> f32 {
        self.tracks_scroll_offset_y
    }

    pub fn is_animating(&self) -> bool {
        self.camera_x.is_animating()
            || self.camera_y.is_animating()
            || self.expansion.is_animating()
    }

    pub fn viewport_rect(&self) -> RectF64 {
        RectF64::new(
            self.pan_x,
            self.pan_y,
            self.config.viewport_width,
            self.config.viewport_height,
        )
    }

    pub fn context_track_ids(&self) -> Vec<i64> {
        self.selected_tracks.iter().map(|t| t.track_id).collect()
    }

    pub fn rebuild_tiles(&mut self) -> MosaicTileDiff {
        let expanded_tile = self.selection.as_ref().map(|s| s.base_rect);
        let diff = self.tile_model.update(
            self.snapshot.albums.len(),
            self.snapshot.generation,
            self.viewport_rect(),
            expanded_tile,
        );
        // Mirror `AlbumMosaicPage.qml:120` destruction safety: if the selected
        // tile is no longer present (e.g. empty library or empty viewport during
        // layout), clear stale state rather than keeping a dangling overlay.
        if let Some(sel) = &self.selection
            && self.tile_model.tile_by_key(&sel.tile_key).is_none()
            && self.snapshot.albums.is_empty()
        {
            self.clear_selection_immediately();
        }
        diff
    }

    /// Computes projected screen-space rects for all active tiles.
    pub fn projected_tiles(&self) -> Vec<ProjectedTile> {
        let selected_rect = self.selection.as_ref().map(|s| s.base_rect);
        let selected_key = self.selection.as_ref().map(|s| s.tile_key.as_str());
        let expansion = self.expansion.value();
        let mut out = Vec::with_capacity(self.tile_model.tiles().len());
        for tile in self.tile_model.tiles() {
            let target = layout::layout_rect(tile.world_rect, selected_rect);
            let screen = layout::interpolate_tile_screen_rect(
                tile.world_rect,
                target,
                expansion,
                self.pan_x,
                self.pan_y,
            );
            let is_selected = selected_key == Some(tile.key.as_str());
            out.push(ProjectedTile {
                key: tile.key.clone(),
                chunk_x: tile.chunk_x,
                chunk_y: tile.chunk_y,
                slot: tile.slot,
                album_index: tile.album_index,
                world_rect: tile.world_rect,
                target_world_rect: target,
                screen_rect: screen,
                is_selected,
                label_opacity: layout::tile_label_opacity(is_selected, expansion),
                label_visible: layout::tile_text_visible(screen.width, screen.height),
                pinned: tile.pinned,
            });
        }
        out
    }

    /// Applies an updated filtered snapshot from the host.
    ///
    /// - When `filter_text` changes: mirrors `AlbumMosaicPage.qml:35` (`closeAlbum(); panX=0; panY=0`),
    ///   closes context menu, clears stale selection/tracks immediately so old filtered albums never linger.
    /// - When only `generation` / album list changes with the same `filter_text`: keeps pan position,
    ///   closes selection if the selected album disappeared or shifted away from its tile slot.
    pub fn sync_snapshot(&mut self, next: MosaicSnapshot) -> Vec<MosaicEvent> {
        let mut events = Vec::new();
        let filter_changed = next.filter_text != self.snapshot.filter_text;
        let count_changed = next.albums.len() != self.snapshot.albums.len();
        let prev_generation = self.snapshot.generation;
        self.snapshot = next;

        if filter_changed {
            self.context_menu = None;
            self.hovered_tile_key = None;
            self.details_hovered = false;
            self.drag.cancel();
            self.pending = None;
            if let Some(prev) = self.clear_selection_immediately() {
                events.push(MosaicEvent::SelectionCleared {
                    previous_album_id: prev,
                });
            }
            self.stop_camera();
            if self.pan_x != 0.0 || self.pan_y != 0.0 {
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.camera_x.snap(0.0);
                self.camera_y.snap(0.0);
                events.push(MosaicEvent::CameraChanged {
                    pan_x: 0.0,
                    pan_y: 0.0,
                });
            }
        } else {
            if let Some(p) = &self.pending {
                let pending_expected = self.snapshot.albums.get(p.album_index).map(|a| a.album_id);
                if count_changed || pending_expected != Some(p.album_id) {
                    self.pending = None;
                }
            }

            if let Some(sel) = self.selection.clone() {
                let expected_album = self
                    .snapshot
                    .albums
                    .get(sel.album_index)
                    .map(|a| a.album_id);
                let still_matches = !count_changed && expected_album == Some(sel.album_id);
                if !still_matches {
                    self.context_menu = None;
                    self.details_hovered = false;
                    self.pending = None;
                    if let Some(prev) = self.clear_selection_immediately() {
                        events.push(MosaicEvent::SelectionCleared {
                            previous_album_id: prev,
                        });
                    }
                } else if prev_generation != self.snapshot.generation {
                    // Invalidate stale tracks, selection row, scroll offset, and open menus
                    // immediately, mint a new request token, and ask the host to reload
                    // (unless the overlay is already collapsing closed or switching away).
                    self.invalidate_tracks();
                    let request_token = self.allocate_request_token();
                    if let Some(active) = self.selection.as_mut() {
                        active.request_token = request_token;
                    }
                    if self.expansion.target() > 0.0 {
                        events.push(MosaicEvent::AlbumSelected {
                            album_id: sel.album_id,
                            tile_key: sel.tile_key,
                            generation: self.snapshot.generation,
                            request_token,
                        });
                    }
                }
            } else if prev_generation != self.snapshot.generation {
                self.context_menu = None;
            }
        }

        self.rebuild_tiles();
        events
    }

    /// Accepts a tracks snapshot only if it matches the currently selected `album_id`,
    /// current snapshot `generation`, and active per-selection `request_token`, while
    /// the detail overlay is not collapsing away.
    pub fn sync_tracks(&mut self, incoming: MosaicTrackSnapshot) -> bool {
        let Some(sel) = &self.selection else {
            return false;
        };
        if self.expansion.target() <= 0.0
            || sel.request_token == 0
            || incoming.album_id != sel.album_id
            || incoming.generation != self.snapshot.generation
            || incoming.request_token != sel.request_token
        {
            return false;
        }
        // Extra safety: never mix tracks belonging to a different album ID.
        let filtered: Vec<MosaicTrackItem> = incoming
            .tracks
            .iter()
            .filter(|t| t.album_id == sel.album_id)
            .cloned()
            .collect();
        let next_tracks: Arc<[MosaicTrackItem]> = Arc::from(filtered);
        if let Some(selected_tid) = self.selected_track_id
            && !next_tracks.iter().any(|t| t.track_id == selected_tid)
        {
            self.selected_track_id = None;
        }
        if let Some(menu) = &self.context_menu {
            let still_compatible = menu.album_id == sel.album_id
                && menu.generation == self.snapshot.generation
                && menu.request_token == sel.request_token
                && next_tracks.iter().any(|t| {
                    t.track_id == menu.track_id
                        && t.is_local() == menu.is_local
                        && t.is_radio == menu.is_radio
                });
            if !still_compatible {
                self.context_menu = None;
            }
        }
        self.selected_tracks = next_tracks;
        self.selected_tracks_album_id = Some(sel.album_id);
        self.selected_tracks_generation = Some(incoming.generation);
        self.selected_tracks_request_token = Some(incoming.request_token);
        true
    }

    pub fn sync_config(&mut self, next: MosaicConfig) -> Vec<MosaicEvent> {
        let mut events = Vec::new();
        let motion_disabled = !next.motion_active();
        let sidebar_changed = next.sidebar_width != self.config.sidebar_width;
        if next.playlist_mode != self.config.playlist_mode {
            self.context_menu = None;
        }
        self.config = next;
        if motion_disabled && self.is_animating() {
            let (pan_x, _) = self.camera_x.advance(f64::INFINITY);
            let (pan_y, _) = self.camera_y.advance(f64::INFINITY);
            if pan_x != self.pan_x || pan_y != self.pan_y {
                self.pan_x = pan_x;
                self.pan_y = pan_y;
                events.push(MosaicEvent::CameraChanged {
                    pan_x: self.pan_x,
                    pan_y: self.pan_y,
                });
            }
            self.expansion.snap(self.expansion.target());
            if self.expansion.value() == 0.0 {
                events.extend(self.finish_collapse_transition(0.0));
            }
        }
        if sidebar_changed {
            events.extend(self.recenter_active_for_geometry());
        }
        self.rebuild_tiles();
        events
    }

    /// Reuse the original camera formula on window/sidebar resize. Otherwise
    /// shrinking an already-open detail can strand its close/play controls
    /// offscreen. A free, unexpanded wall preserves its pan exactly.
    fn recenter_active_for_geometry(&mut self) -> Option<MosaicEvent> {
        let rect=self.selection.as_ref()?.base_rect;
        if self.expansion.target()<=0.0 { return None; }
        let (x,y)=layout::compute_camera_target(rect,self.config.viewport_width,self.config.viewport_height,self.config.sidebar_width);
        self.set_camera(x,y).then_some(MosaicEvent::CameraChanged {pan_x:x,pan_y:y})
    }

    pub fn set_viewport(&mut self, width: f64, height: f64) -> Vec<MosaicEvent> {
        if self.config.viewport_width == width && self.config.viewport_height == height {
            return Vec::new();
        }
        self.config.viewport_width = if width.is_finite() { width } else { 0.0 };
        self.config.viewport_height = if height.is_finite() { height } else { 0.0 };
        let event=self.recenter_active_for_geometry();
        self.rebuild_tiles();
        event.into_iter().collect()
    }

    pub fn set_camera(&mut self, pan_x: f64, pan_y: f64) -> bool {
        if !pan_x.is_finite() || !pan_y.is_finite() {
            return false;
        }
        self.stop_camera();
        if self.pan_x == pan_x && self.pan_y == pan_y {
            return false;
        }
        self.pan_x = pan_x;
        self.pan_y = pan_y;
        self.camera_x.snap(pan_x);
        self.camera_y.snap(pan_y);
        self.rebuild_tiles();
        true
    }

    pub fn set_hovered_tile(&mut self, key: Option<String>) {
        self.hovered_tile_key = key;
    }

    pub fn set_details_hovered(&mut self, hovered: bool) {
        self.details_hovered = hovered;
    }

    pub fn set_tracks_scroll_offset_y(&mut self, offset_y: f32) {
        if offset_y.is_finite() {
            self.tracks_scroll_offset_y = offset_y.min(0.0);
        }
    }

    /// Selects a tile by its stable `tile_key` (`AlbumMosaicPage.qml:61-77`).
    /// When a different album is already expanded, queues it behind the collapse animation.
    pub fn open_tile_by_key(&mut self, tile_key: &str, now_ms: f64) -> Vec<MosaicEvent> {
        if self.context_menu.is_some() {
            return Vec::new();
        }
        let Some(tile) = self.tile_model.tile_by_key(tile_key).cloned() else {
            return Vec::new();
        };
        let Some(album) = self.snapshot.albums.get(tile.album_index) else {
            return Vec::new();
        };
        let album_id = album.album_id;
        if let Some(sel) = &self.selection {
            if sel.tile_key == tile_key {
                // `AlbumMosaicPage.qml:147`: TapHandler disabled on already-selected tile.
                return Vec::new();
            }
            if self.expansion.value() > 0.0 {
                self.pending = Some(PendingSelection {
                    album_id,
                    tile_key: tile.key,
                    base_rect: tile.world_rect,
                    album_index: tile.album_index,
                });
                let snapped = self.expansion.animate_to(
                    0.0,
                    now_ms,
                    ANIMATION_BASE_MS,
                    self.config.motion_enabled,
                    self.config.bright_motion_style,
                    self.config.reduced_motion,
                );
                if snapped {
                    return self.finish_collapse_transition(now_ms);
                }
                return Vec::new();
            }
        }
        self.activate_album_internal(
            album_id,
            tile.key,
            tile.world_rect,
            tile.album_index,
            now_ms,
        )
    }

    /// Starts collapsing the active album (`AlbumMosaicPage.qml:36-40`).
    pub fn close_album(&mut self, now_ms: f64) -> Vec<MosaicEvent> {
        self.pending = None;
        self.context_menu = None;
        self.details_hovered = false;
        self.stop_camera();
        if self.selection.is_none() {
            return Vec::new();
        }
        if self.expansion.value() > 0.0 {
            let snapped = self.expansion.animate_to(
                0.0,
                now_ms,
                ANIMATION_BASE_MS,
                self.config.motion_enabled,
                self.config.bright_motion_style,
                self.config.reduced_motion,
            );
            if snapped {
                return self.finish_collapse_transition(now_ms);
            }
            Vec::new()
        } else {
            let mut events = Vec::new();
            if let Some(prev) = self.clear_selection_immediately() {
                events.push(MosaicEvent::SelectionCleared {
                    previous_album_id: prev,
                });
            }
            self.rebuild_tiles();
            events
        }
    }

    /// Handles Escape (`AlbumMosaicPage.qml:78` + `ContextMenu.qml:38-41`).
    /// Closes the context menu first if open; otherwise closes the expanded album.
    pub fn handle_escape(&mut self, now_ms: f64) -> (bool, Vec<MosaicEvent>) {
        if self.context_menu.is_some() {
            self.context_menu = None;
            return (true, Vec::new());
        }
        if self.selection.is_some() {
            return (true, self.close_album(now_ms));
        }
        (false, Vec::new())
    }

    /// Advances active camera and expansion animations. Returns `(still_animating, events)`.
    pub fn tick(&mut self, now_ms: f64) -> (bool, Vec<MosaicEvent>) {
        let mut events = Vec::new();
        let (next_pan_x, _) = self.camera_x.advance(now_ms);
        let (next_pan_y, _) = self.camera_y.advance(now_ms);
        if next_pan_x != self.pan_x || next_pan_y != self.pan_y {
            self.pan_x = next_pan_x;
            self.pan_y = next_pan_y;
            self.rebuild_tiles();
            events.push(MosaicEvent::CameraChanged {
                pan_x: self.pan_x,
                pan_y: self.pan_y,
            });
        }

        let (_, expand_finished) = self.expansion.advance(now_ms);
        if expand_finished && self.expansion.value() == 0.0 {
            events.extend(self.finish_collapse_transition(now_ms));
        }

        (self.is_animating(), events)
    }

    // -- Pointer drag & wheel interactions (`AlbumMosaicPage.qml:159-177`) --

    pub fn begin_wall_press(&mut self, x: f64, y: f64) -> bool {
        if self.details_hovered || self.context_menu.is_some() {
            return false;
        }
        self.drag.begin_press(x, y, self.pan_x, self.pan_y);
        true
    }

    pub fn update_wall_drag(&mut self, x: f64, y: f64) -> Vec<MosaicEvent> {
        if self.details_hovered || self.context_menu.is_some() {
            self.drag.cancel();
            return Vec::new();
        }
        let Some((new_x, new_y, just_activated)) = self.drag.update_move(x, y) else {
            return Vec::new();
        };
        if just_activated {
            self.stop_camera();
        }
        if !new_x.is_finite() || !new_y.is_finite() {
            return Vec::new();
        }
        if new_x == self.pan_x && new_y == self.pan_y {
            return Vec::new();
        }
        self.pan_x = new_x;
        self.pan_y = new_y;
        self.camera_x.snap(new_x);
        self.camera_y.snap(new_y);
        self.rebuild_tiles();
        vec![MosaicEvent::CameraChanged {
            pan_x: self.pan_x,
            pan_y: self.pan_y,
        }]
    }

    pub fn end_wall_press(&mut self) -> bool {
        self.drag.end_press()
    }

    pub fn cancel_wall_drag(&mut self) {
        self.drag.cancel();
    }

    /// Click handler on a tile: suppressed immediately after a drag gesture or
    /// while `SongContextMenu` is open.
    pub fn click_tile(&mut self, tile_key: &str, now_ms: f64) -> Vec<MosaicEvent> {
        if self.drag.is_active() || self.drag.take_click_suppression() || self.context_menu.is_some() {
            return Vec::new();
        }
        self.open_tile_by_key(tile_key, now_ms)
    }

    /// Click handler bound to the tile identity captured at render time.
    /// Rejects stale clicks if the snapshot generation changed or the slot now
    /// maps to a different album.
    pub fn click_tile_bound(
        &mut self,
        binding: &MosaicTileBinding,
        now_ms: f64,
    ) -> Vec<MosaicEvent> {
        if self.drag.is_active() || self.drag.take_click_suppression() || self.context_menu.is_some() {
            return Vec::new();
        }
        if binding.generation != self.snapshot.generation {
            return Vec::new();
        }
        let Some(tile) = self.tile_model.tile_by_key(&binding.tile_key) else {
            return Vec::new();
        };
        if self
            .snapshot
            .albums
            .get(tile.album_index)
            .map(|a| a.album_id)
            != Some(binding.album_id)
        {
            return Vec::new();
        }
        self.open_tile_by_key(&binding.tile_key, now_ms)
    }

    pub fn apply_wall_wheel_delta(&mut self, pan_dx: f64, pan_dy: f64) -> Vec<MosaicEvent> {
        if self.details_hovered || self.context_menu.is_some() {
            return Vec::new();
        }
        if !pan_dx.is_finite() || !pan_dy.is_finite() || (pan_dx == 0.0 && pan_dy == 0.0) {
            return Vec::new();
        }
        self.stop_camera();
        let next_x = self.pan_x + pan_dx;
        let next_y = self.pan_y + pan_dy;
        if !next_x.is_finite() || !next_y.is_finite() {
            return Vec::new();
        }
        self.pan_x = next_x;
        self.pan_y = next_y;
        self.camera_x.snap(next_x);
        self.camera_y.snap(next_y);
        self.rebuild_tiles();
        vec![MosaicEvent::CameraChanged {
            pan_x: self.pan_x,
            pan_y: self.pan_y,
        }]
    }

    // -- Track rows & context menu actions --

    pub fn request_play_all(&self) -> Option<MosaicEvent> {
        let sel = self.valid_selection_for_tracks()?;
        Some(MosaicEvent::PlayAllRequested {
            album_id: sel.album_id,
            track_ids: self.context_track_ids(),
            generation: self.snapshot.generation,
            request_token: sel.request_token,
        })
    }

    pub fn request_play_all_bound(
        &self,
        album_id: i64,
        generation: u64,
        request_token: u64,
    ) -> Option<MosaicEvent> {
        let sel = self.valid_selection_for_tracks()?;
        if sel.album_id != album_id
            || self.snapshot.generation != generation
            || sel.request_token != request_token
        {
            return None;
        }
        self.request_play_all()
    }

    pub fn select_track_row(&mut self, row_index: usize) -> bool {
        let Some(binding) = self.track_binding(row_index) else {
            return false;
        };
        self.select_track_bound(binding)
    }

    pub fn select_track_bound(&mut self, binding: MosaicTrackBinding) -> bool {
        let Some((_, track)) = self.resolve_bound_track(binding) else {
            return false;
        };
        let track_id = track.track_id;
        if self.selected_track_id == Some(track_id) {
            return false;
        }
        self.selected_track_id = Some(track_id);
        true
    }

    pub fn activate_track_row(&self, row_index: usize) -> Option<MosaicEvent> {
        let binding = self.track_binding(row_index)?;
        self.activate_track_bound(binding)
    }

    pub fn activate_track_bound(&self, binding: MosaicTrackBinding) -> Option<MosaicEvent> {
        let (row_index, track) = self.resolve_bound_track(binding)?;
        if !track.available {
            return None;
        }
        Some(MosaicEvent::TrackActivated {
            album_id: binding.album_id,
            track_id: track.track_id,
            row_index,
            context_track_ids: self.context_track_ids(),
            generation: binding.generation,
            request_token: binding.request_token,
        })
    }

    pub fn open_context_menu(&mut self, row_index: usize, cursor_x: f32, cursor_y: f32) -> bool {
        let Some(binding) = self.track_binding(row_index) else {
            return false;
        };
        self.open_context_menu_bound(binding, cursor_x, cursor_y)
    }

    pub fn open_context_menu_bound(
        &mut self,
        binding: MosaicTrackBinding,
        cursor_x: f32,
        cursor_y: f32,
    ) -> bool {
        let Some((row_index, track)) = self.resolve_bound_track(binding) else {
            return false;
        };
        let track_id = track.track_id;
        let is_local = track.is_local();
        let is_radio = track.is_radio;
        self.drag.cancel();
        self.context_menu = Some(MosaicContextMenuState {
            track_id,
            album_id: binding.album_id,
            generation: binding.generation,
            request_token: binding.request_token,
            row_index,
            cursor_x,
            cursor_y,
            is_local,
            is_radio,
        });
        true
    }

    pub fn close_context_menu(&mut self) -> bool {
        self.context_menu.take().is_some()
    }

    pub fn trigger_track_command(
        &self,
        command: MosaicTrackCommand,
        row_index: usize,
    ) -> Option<MosaicEvent> {
        let binding = self.track_binding(row_index)?;
        self.trigger_track_command_bound(command, binding)
    }

    pub fn trigger_track_command_bound(
        &self,
        command: MosaicTrackCommand,
        binding: MosaicTrackBinding,
    ) -> Option<MosaicEvent> {
        let (row_index, track) = self.resolve_bound_track(binding)?;
        if !layout::is_track_command_enabled(
            command,
            track.is_local(),
            track.is_radio,
            self.config.playlist_mode,
        ) {
            return None;
        }
        if command == MosaicTrackCommand::PlayNow && !track.available {
            return None;
        }
        Some(MosaicEvent::TrackCommandRequested {
            command,
            album_id: binding.album_id,
            track_id: track.track_id,
            row_index,
            context_track_ids: self.context_track_ids(),
            generation: binding.generation,
            request_token: binding.request_token,
        })
    }

    pub fn trigger_menu_command(&mut self, command: MosaicTrackCommand) -> Option<MosaicEvent> {
        let menu = self.context_menu.take()?;
        let binding = MosaicTrackBinding {
            album_id: menu.album_id,
            track_id: menu.track_id,
            generation: menu.generation,
            request_token: menu.request_token,
        };
        let (row_index, track) = self.resolve_bound_track(binding)?;
        if !layout::is_track_command_enabled(
            command,
            track.is_local(),
            track.is_radio,
            self.config.playlist_mode,
        ) {
            return None;
        }
        if command == MosaicTrackCommand::PlayNow && !track.available {
            return None;
        }
        let track_id = track.track_id;
        Some(MosaicEvent::TrackCommandRequested {
            command,
            album_id: binding.album_id,
            track_id,
            row_index,
            context_track_ids: self.context_track_ids(),
            generation: binding.generation,
            request_token: binding.request_token,
        })
    }

    pub fn trigger_menu_command_bound(
        &mut self,
        command: MosaicTrackCommand,
        binding: MosaicTrackBinding,
    ) -> Option<MosaicEvent> {
        let menu = self.context_menu.as_ref()?;
        if menu.album_id != binding.album_id
            || menu.track_id != binding.track_id
            || menu.generation != binding.generation
            || menu.request_token != binding.request_token
        {
            return None;
        }
        self.trigger_menu_command(command)
    }

    // -- Internal helpers --

    fn allocate_request_token(&mut self) -> u64 {
        let token = if self.next_request_token == 0 {
            1
        } else {
            self.next_request_token
        };
        self.next_request_token = token.wrapping_add(1);
        if self.next_request_token == 0 {
            self.next_request_token = 1;
        }
        token
    }

    fn valid_selection_for_tracks(&self) -> Option<&MosaicSelection> {
        let sel = self.selection.as_ref()?;
        if self.expansion.target() <= 0.0 || sel.request_token == 0 {
            return None;
        }
        if self.selected_tracks_album_id == Some(sel.album_id)
            && self.selected_tracks_generation == Some(self.snapshot.generation)
            && self.selected_tracks_request_token == Some(sel.request_token)
        {
            Some(sel)
        } else {
            None
        }
    }

    fn resolve_bound_track(
        &self,
        binding: MosaicTrackBinding,
    ) -> Option<(usize, &MosaicTrackItem)> {
        let sel = self.valid_selection_for_tracks()?;
        if binding.album_id != sel.album_id
            || binding.generation != self.snapshot.generation
            || binding.request_token != sel.request_token
        {
            return None;
        }
        self.selected_tracks
            .iter()
            .enumerate()
            .find(|(_, t)| t.track_id == binding.track_id && t.album_id == sel.album_id)
    }

    fn invalidate_tracks(&mut self) {
        self.selected_tracks = Arc::from([]);
        self.selected_tracks_album_id = None;
        self.selected_tracks_generation = None;
        self.selected_tracks_request_token = None;
        self.selected_track_id = None;
        self.context_menu = None;
        self.tracks_scroll_offset_y = 0.0;
        self.tracks_scroll_reset_serial = self.tracks_scroll_reset_serial.wrapping_add(1);
    }

    fn stop_camera(&mut self) {
        self.camera_x.snap(self.pan_x);
        self.camera_y.snap(self.pan_y);
    }

    fn clear_selection_immediately(&mut self) -> Option<i64> {
        let prev = self.selection.take().map(|s| s.album_id);
        self.details_hovered = false;
        self.invalidate_tracks();
        prev
    }

    fn finish_collapse_transition(&mut self, now_ms: f64) -> Vec<MosaicEvent> {
        let mut events = Vec::new();
        let pending = self.pending.take();
        if let Some(prev) = self.clear_selection_immediately() {
            events.push(MosaicEvent::SelectionCleared {
                previous_album_id: prev,
            });
        }
        self.rebuild_tiles();
        if let Some(next) = pending
            && self
                .snapshot
                .albums
                .get(next.album_index)
                .is_some_and(|a| a.album_id == next.album_id)
        {
            events.extend(self.activate_album_internal(
                next.album_id,
                next.tile_key,
                next.base_rect,
                next.album_index,
                now_ms,
            ));
        }
        events
    }

    fn activate_album_internal(
        &mut self,
        album_id: i64,
        tile_key: String,
        base_rect: RectF64,
        album_index: usize,
        now_ms: f64,
    ) -> Vec<MosaicEvent> {
        let mut events = Vec::new();
        self.stop_camera();
        self.invalidate_tracks();
        let request_token = self.allocate_request_token();

        self.selection = Some(MosaicSelection {
            album_id,
            tile_key: tile_key.clone(),
            base_rect,
            album_index,
            request_token,
        });
        self.expansion.snap(0.0);
        self.rebuild_tiles();

        events.push(MosaicEvent::AlbumSelected {
            album_id,
            tile_key,
            generation: self.snapshot.generation,
            request_token,
        });

        let (cam_x_to, cam_y_to) = layout::compute_camera_target(
            base_rect,
            self.config.viewport_width,
            self.config.viewport_height,
            self.config.sidebar_width,
        );
        let snap_x = self.camera_x.animate_to(
            cam_x_to,
            now_ms,
            ANIMATION_BASE_MS,
            self.config.motion_enabled,
            self.config.bright_motion_style,
            self.config.reduced_motion,
        );
        let snap_y = self.camera_y.animate_to(
            cam_y_to,
            now_ms,
            ANIMATION_BASE_MS,
            self.config.motion_enabled,
            self.config.bright_motion_style,
            self.config.reduced_motion,
        );
        self.expansion.animate_to(
            1.0,
            now_ms,
            ANIMATION_BASE_MS,
            self.config.motion_enabled,
            self.config.bright_motion_style,
            self.config.reduced_motion,
        );
        if snap_x || snap_y {
            let next_x = self.camera_x.value();
            let next_y = self.camera_y.value();
            if next_x != self.pan_x || next_y != self.pan_y {
                self.pan_x = next_x;
                self.pan_y = next_y;
                self.rebuild_tiles();
                events.push(MosaicEvent::CameraChanged {
                    pan_x: self.pan_x,
                    pan_y: self.pan_y,
                });
            }
        }
        events
    }
}
