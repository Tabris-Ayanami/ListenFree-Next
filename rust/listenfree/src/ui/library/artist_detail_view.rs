use std::{cell::Cell, collections::HashSet, path::Path, rc::Rc, sync::Arc};

use cntp_i18n::tr;
use gpui::*;
use prelude::FluentBuilder;
use rustc_hash::FxHashMap;

use crate::ui::{
    app::Pool,
    caching::meliora_cache,
    components::scrollbar::floating_scrollbar,
    library::context_menus::{play_from_track_listing, queue_items_from_tracks},
    models::{PlaybackInfo, is_track_available_snapshot},
    theme::Theme,
};
use meliora_library::{
    db,
    types::{Album, DBString, Track},
};
use meliora_playback::thread::PlaybackState;
use meliora_ui_core::selection::{TrackSelectionState, is_primary_modifier};

mod album_sections;
mod artist_backdrop;
mod artist_visual;
#[allow(dead_code)]
mod hero_layout;
mod listenfree_album_sections;
mod listenfree_hero;

pub(crate) use artist_backdrop::clear as clear_artist_window_backdrop;
pub(crate) use artist_backdrop::init_global as init_artist_window_backdrop;
pub(crate) use artist_backdrop::is_active as artist_backdrop_active;
pub(crate) use artist_backdrop::observe as observe_artist_window_backdrop;
pub(crate) use artist_backdrop::render_full_window_background as render_artist_window_background;
pub(crate) use artist_visual::clear_memory_cache as clear_artist_visual_cache;

use album_sections::{GridNavAction, SectionKey, SongCellMetrics, TrackGroupInput};
use listenfree_album_sections::{ArtistAlbumGroup, ArtistTrackCell};

/// Evaluates track availability once per reload against the background snapshot
/// so UI rendering never calls `Path::exists()` on the UI thread.
fn availability_map(cx: &App, tracks: &[Track]) -> Arc<Vec<bool>> {
    Arc::new(
        tracks
            .iter()
            .map(|track| is_track_available_snapshot(cx, track))
            .collect(),
    )
}

/// True when the currently playing track path belongs to `tracks` and is
/// considered available in the snapshot.
fn contains_current_track(
    current_path: Option<&Path>,
    tracks: &[Track],
    available: &[bool],
) -> bool {
    current_path.is_some_and(|current| {
        tracks
            .iter()
            .zip(available.iter())
            .any(|(track, &is_available)| is_available && current == track.location.as_path())
    })
}

fn initial_cell_metrics() -> SongCellMetrics {
    album_sections::compute_sections_layout(
        hero_layout::FALLBACK_PAGE_WIDTH,
        hero_layout::expanded_hero_height(
            hero_layout::FALLBACK_PAGE_WIDTH,
            hero_layout::FALLBACK_PAGE_HEIGHT,
            false,
            hero_layout::DEFAULT_ARTIST_IMAGE_ASPECT,
        ),
        false,
        &[],
    )
    .cell_metrics
}

fn same_album_group_structure(lhs: &[ArtistAlbumGroup], rhs: &[ArtistAlbumGroup]) -> bool {
    lhs.len() == rhs.len()
        && lhs.iter().zip(rhs.iter()).all(|(a, b)| {
            a.key == b.key
                && a.title == b.title
                && a.cover_track_id == b.cover_track_id
                && a.deduped_indices == b.deduped_indices
        })
}

fn artist_filter_index(tracks:&[Track],groups:&[ArtistAlbumGroup],artist:&str)->meliora_ui_core::route_filter::RouteFilterIndex {
    use meliora_ui_core::route_filter::{FilterText,RouteFilterIndex};
    RouteFilterIndex::new(groups.iter().flat_map(|group|{
        let album=group.title.as_ref().map(|a|a.as_ref()).unwrap_or("");
        let album_artist=group.album.as_ref().and_then(|a|a.artist_display_override.as_ref()).map(|x|x.0.as_ref()).unwrap_or(artist);
        group.deduped_indices.iter().filter_map(move|idx|tracks.get(*idx).map(|track|{
            let name=track.artist_names.as_ref().map(|x|x.0.as_ref()).filter(|s|!s.trim().is_empty()).unwrap_or(album_artist);
            (track.id,FilterText::new(track.title.0.to_string(),[name.to_owned(),album.to_owned()]))
        }))
    }))
}
fn remap_filtered_groups(groups:&[ArtistAlbumGroup],selected:&[usize],tracks:&[Track])->Vec<ArtistAlbumGroup>{
    let mut map=vec![None;tracks.len()];
    for (new,&old) in selected.iter().enumerate(){if let Some(slot)=map.get_mut(old){*slot=Some(new);}}
    groups.iter().filter_map(|group|{
        let retained:Vec<(usize,usize)>=group.deduped_indices.iter().filter_map(|&old|map.get(old).copied().flatten().map(|new|(old,new))).collect();
        if retained.is_empty(){return None;}
        let mut filtered=group.clone();
        filtered.cover_track_id=tracks.get(retained[0].0).map(|t|t.id);
        filtered.deduped_indices=retained.into_iter().map(|(_,new)|new).collect();
        Some(filtered)
    }).collect()
}

pub struct ArtistDetailView {
    artist_id: i64,
    backdrop: Entity<artist_backdrop::ArtistBackdrop>,
    visual: Entity<artist_visual::ArtistVisualController>,
    favorite_host:Entity<super::local_favorites::LocalFavorites>,
    artist_name: Option<DBString>,
    all_tracks: Arc<Vec<Track>>,
    all_tracks_available: Arc<Vec<bool>>,
    all_groups: Vec<ArtistAlbumGroup>,
    route_query:String,
    route_suggestions:Vec<String>,
    route_index:meliora_ui_core::route_filter::RouteFilterIndex,
    deduped_tracks: Arc<Vec<Track>>,
    visual_tracks: Arc<Vec<Track>>,
    deduped_tracks_available: Arc<Vec<bool>>,
    album_groups: Vec<ArtistAlbumGroup>,
    track_cell_views: Entity<FxHashMap<usize, Entity<ArtistTrackCell>>>,
    cell_layout: Entity<SongCellMetrics>,
    selection: Entity<TrackSelectionState<i64>>,
    list_focused: Entity<bool>,
    focus_handle: FocusHandle,
    focus_subscriptions: Vec<Subscription>,
    scroll_handle: ScrollHandle,
    nav_model: Entity<super::NavigationHistory>,
    /// Incremented per full reload so slower stale queries are discarded.
    load_generation: u64,
    /// Set true after the first async `reload` lands to avoid flashing unknown artist.
    loaded: bool,
    /// Actual measured content viewport `(width, height)` from `canvas` probe.
    measured_size: Option<(f32, f32)>,
    pending_measured_size: Rc<Cell<Option<(f32, f32)>>>,
    /// Tracks last rendered downward scroll offset to keep sticky hero and
    /// virtualized rows synced without emitting idle redraw frames.
    last_scroll_offset: Rc<Cell<f32>>,
    pending_scroll_sync: Rc<Cell<bool>>,
    /// Async library loading can clamp a restored offset before real rows exist.
    pending_scroll_restore: Option<f32>,
    /// Tracks the last `(frame_id, rounded_win_w, rounded_win_h)` published to
    /// `ArtistWindowBackdrop` so `cx.defer` is only queued on real changes.
    last_published_backdrop: Option<(Option<ImageId>, u32, u32)>,
}

impl ArtistDetailView {
    pub(super) fn new(
        cx: &mut App,
        artist_id: i64,
        nav_model: Entity<super::NavigationHistory>,
        initial_scroll_offset: Option<f32>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            // Observe track & playback state changes once at the view level so
            // the sticky hero Play/Pause control and active row highlights stay live.
            if cx.has_global::<PlaybackInfo>() {
                let current_track = cx.global::<PlaybackInfo>().current_track.clone();
                cx.observe(&current_track, |_, _, cx| cx.notify()).detach();
                let playback_state = cx.global::<PlaybackInfo>().playback_state.clone();
                cx.observe(&playback_state, |_, _, cx| cx.notify()).detach();
            }

            let track_cell_views = cx.new(|_| FxHashMap::default());
            let cell_layout = cx.new(|_| initial_cell_metrics());
            let selection = cx.new(|_| TrackSelectionState::new());
            let list_focused = cx.new(|_| false);
            let focus_handle = cx.focus_handle();

            let backdrop=cx.new(|_|artist_backdrop::ArtistBackdrop::new());
            cx.observe(&backdrop,|_,_,cx|cx.notify()).detach();
            let visual=cx.new(|_|artist_visual::ArtistVisualController::new());
            cx.observe(&visual,|_,_,cx|cx.notify()).detach();
            let favorite_host=super::local_favorites::host(cx);
            cx.observe(&favorite_host,|_,_,cx|cx.notify()).detach();
            let animated_sidebar_width =
                cx.global::<crate::ui::models::Models>().animated_sidebar_width.clone();
            cx.observe(&animated_sidebar_width, |_, _, cx| cx.notify()).detach();
            let mut this = Self {
                artist_id,backdrop,visual,favorite_host,
                artist_name: None,
                all_tracks:Arc::new(Vec::new()),
                all_tracks_available:Arc::new(Vec::new()),
                all_groups:Vec::new(),
                route_query:String::new(),
                route_suggestions:Vec::new(),
                route_index:Default::default(),
                deduped_tracks: Arc::new(Vec::new()),
                visual_tracks: Arc::new(Vec::new()),
                deduped_tracks_available: Arc::new(Vec::new()),
                album_groups: Vec::new(),
                track_cell_views,
                cell_layout,
                selection,
                list_focused,
                focus_handle,
                focus_subscriptions: Vec::new(),
                scroll_handle: ScrollHandle::new(),
                nav_model: nav_model.clone(),
                load_generation: 0,
                loaded: false,
                measured_size: None,
                pending_measured_size: Rc::new(Cell::new(None)),
                last_scroll_offset: Rc::new(Cell::new(0.0)),
                pending_scroll_sync: Rc::new(Cell::new(false)),
                pending_scroll_restore: initial_scroll_offset.filter(|y| y.is_finite() && *y < 0.0),
                last_published_backdrop: None,
            };
            this.reload(cx);

            cx.observe(&nav_model,|this:&mut Self,nav,cx|{
                if nav.read(cx).current()==super::ViewSwitchMessage::Artist(this.artist_id)
                    && !artist_backdrop::matches_artist(this.artist_id, cx)
                {
                    this.last_published_backdrop = None;
                    cx.notify();
                }
                if !this.loaded||nav.read(cx).current()!=super::ViewSwitchMessage::Artist(this.artist_id){return;}
                let scope=super::ViewSwitchMessage::Artist(this.artist_id);
                let query=nav.read(cx).route_filter(scope).to_owned();
                if query!=this.route_query {
                    this.pending_scroll_restore=Some(this.get_scroll_offset());
                    this.route_query=query;
                    this.refresh_visible(cx);
                }else if nav.read(cx).route_suggestions(scope)!=this.route_suggestions.as_slice()
                    ||nav.read(cx).route_title(scope)!=Some(this.artist_name.as_ref().map(|a|a.0.as_ref()).unwrap_or("")) {
                    this.publish_route_metadata(cx);
                }
            }).detach();
            // Refresh open detail views after library rescans (matches ReleaseView).
            let scan_state = cx.global::<crate::ui::models::Models>().scan_state.clone();
            cx.observe(&scan_state, |this: &mut Self, e, cx| {
                if e.read(cx).is_complete_with_changes() {
                    this.reload(cx);
                }
            })
            .detach();

            this
        })
    }

    /// Navigation history scroll memory: raw vertical offset of the main `ScrollHandle`.
    pub(super) fn get_scroll_offset(&self) -> f32 {
        self.pending_scroll_restore
            .unwrap_or_else(|| self.scroll_handle.offset().y.into())
    }

    /// Scroll history key (matches `ReleaseView`, see `library::scroll_storage_key`).
    pub(super) fn scroll_storage_key(&self) -> super::ViewSwitchMessage {
        super::ViewSwitchMessage::Artist(self.artist_id)
    }

    fn apply_measured_size(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        self.pending_measured_size.set(None);
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let changed = self
            .measured_size
            .is_none_or(|(pw, ph)| (width - pw).abs() > 0.5 || (height - ph).abs() > 0.5);
        if changed {
            let old_layout = (self.loaded
                && self.measured_size.is_some()
                && self.pending_scroll_restore.is_none())
            .then(|| self.current_sections_layout(cx));
            self.measured_size = Some((width, height));
            if let Some((_, _, hero, old)) = old_layout {
                let (_, _, _, new) = self.current_sections_layout(cx);
                if old.columns != new.columns
                    || old.cell_metrics.row_height != new.cell_metrics.row_height
                {
                    let old_offset = hero_layout::scroll_offset_from_handle_y(
                        self.scroll_handle.offset().y.into(),
                    );
                    let next = album_sections::reflow_scroll_offset(
                        &old,
                        &new,
                        old_offset,
                        hero.hero_height,
                    );
                    if (next - old_offset).abs() > 0.5 {
                        self.pending_scroll_restore = Some(-next);
                    }
                }
            }
            let next_cell_metrics = album_sections::compute_sections_layout(
                width,
                hero_layout::expanded_hero_height(
                    width,
                    height,
                    false,
                    hero_layout::DEFAULT_ARTIST_IMAGE_ASPECT,
                ),
                false,
                &[],
            )
            .cell_metrics;
            self.cell_layout.update(cx, |slot, cx| {
                if *slot != next_cell_metrics {
                    *slot = next_cell_metrics;
                    cx.notify();
                }
            });
            cx.notify();
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        let artist_id = self.artist_id;
        let pool = cx.global::<Pool>().0.clone();

        cx.spawn(async move |this, cx| {
            let loaded = meliora_core::RUNTIME
                .spawn(async move {
                    let artist = db::get_artist_by_id(&pool, artist_id).await.ok();
                    let album_ids = db::list_albums_by_artist(&pool, artist_id)
                        .await
                        .unwrap_or_default();
                    let all_tracks = db::list_all_tracks_by_artist(&pool, artist_id)
                        .await
                        .unwrap_or_else(|_| Arc::new(Vec::new()));

                    // Resolve full Album records (including featured/compilation albums
                    // from the track_artist branch) on the background runtime so headers
                    // show real titles and AlbumContextMenu never blocks the UI thread.
                    let mut album_titles: FxHashMap<i64, String> = album_ids
                        .into_iter()
                        .map(|(id, title)| (id as i64, title))
                        .collect();
                    let mut unique_album_ids = HashSet::new();
                    for track in all_tracks.iter() {
                        if let Some(id) = track.album_id {
                            unique_album_ids.insert(id);
                        }
                    }
                    let mut album_map: FxHashMap<i64, Arc<Album>> = FxHashMap::default();
                    for album_id in unique_album_ids {
                        if let Ok(album) = db::get_album_by_id(&pool, album_id).await {
                            if !album.title.0.trim().is_empty() {
                                album_titles.insert(album_id, album.title.0.as_ref().to_owned());
                            }
                            album_map.insert(album_id, album);
                        }
                    }

                    let group_inputs: Vec<TrackGroupInput> = all_tracks
                        .iter()
                        .map(|track| TrackGroupInput {
                            track_id: track.id,
                            album_id: track.album_id,
                            album_title: track
                                .album_id
                                .and_then(|id| album_titles.get(&id).cloned()),
                        })
                        .collect();
                    let grouped = album_sections::group_tracks_into_album_sections(&group_inputs);
                    let deduped_tracks: Vec<Track> = grouped
                        .deduped_source_indices
                        .iter()
                        .map(|&idx| all_tracks[idx].clone())
                        .collect();
                    let album_groups: Vec<ArtistAlbumGroup> = grouped
                        .sections
                        .into_iter()
                        .map(|section| {
                            let album = match section.key {
                                SectionKey::Album(id) => album_map.get(&id).cloned(),
                                SectionKey::UnknownAlbum => None,
                            };
                            ArtistAlbumGroup {
                                key: section.key,
                                title: section.title.map(SharedString::from),
                                album,
                                cover_track_id: section.cover_track_id,
                                deduped_indices: section.deduped_indices,
                            }
                        })
                        .collect();

                    (artist, Arc::new(deduped_tracks), album_groups)
                })
                .await
                .unwrap_or_else(|_| (None, Arc::new(Vec::new()), Vec::new()));

            let _ = this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }

                let (artist, deduped_tracks, album_groups) = loaded;
                this.artist_name = artist.and_then(|a| a.name.clone());
                this.loaded = true;

                this.all_tracks=deduped_tracks;
                this.all_tracks_available=availability_map(cx,&this.all_tracks);
                this.all_groups=album_groups;
                let artist=this.artist_name.as_ref().map(|a|a.0.as_ref()).unwrap_or("");
                this.visual.update(cx, |visual, cx| visual.refresh(artist, cx));
                this.route_index=artist_filter_index(&this.all_tracks,&this.all_groups,artist);
                let scope=super::ViewSwitchMessage::Artist(this.artist_id);
                this.route_query=this.nav_model.read(cx).route_filter(scope).to_owned();
                this.refresh_visible(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_visible(&mut self,cx:&mut Context<Self>){
        let (tracks,available,groups,suggestions)=if self.route_query.is_empty(){
            (self.all_tracks.clone(),self.all_tracks_available.clone(),self.all_groups.clone(),Vec::new())
        }else{
            let ordered=(0..self.all_tracks.len()).collect::<Vec<_>>();
            let (selected,suggestions)=self.route_index.select(&ordered,|i|self.all_tracks.get(*i).map(|t|t.id),&self.route_query);
            (Arc::new(selected.iter().map(|i|self.all_tracks[*i].clone()).collect()),
                Arc::new(selected.iter().map(|i|self.all_tracks_available[*i]).collect()),
                remap_filtered_groups(&self.all_groups,&selected,&self.all_tracks),suggestions)
        };
        if self.deduped_tracks!=tracks||self.deduped_tracks_available!=available||!same_album_group_structure(&self.album_groups,&groups){
            self.track_cell_views.update(cx,|views,_|views.clear());
        }
        let mut visual_tracks = Vec::with_capacity(tracks.len());
        for group in &groups {
            for &deduped_idx in &group.deduped_indices {
                if let Some(track) = tracks.get(deduped_idx) {
                    visual_tracks.push(track.clone());
                }
            }
        }
        let ordered_ids: Vec<i64> = visual_tracks.iter().map(|t| t.id).collect();
        self.deduped_tracks=tracks;
        self.visual_tracks = Arc::new(visual_tracks);
        self.deduped_tracks_available=available;
        self.album_groups=groups;
        self.selection.update(cx, |sel, cx| {
            if sel.retain_visible(&ordered_ids) {
                cx.notify();
            }
        });
        self.route_suggestions=suggestions;
        self.publish_route_metadata(cx);
        cx.notify();
    }

    fn publish_route_metadata(&self,cx:&mut Context<Self>){
        let title=self.artist_name.as_ref().map(|v|v.0.to_string()).unwrap_or_default();
        let query=self.route_query.clone();let nav=self.nav_model.clone();
        let scope=super::ViewSwitchMessage::Artist(self.artist_id);
        let suggestions=self.route_suggestions.clone();
        cx.defer(move|cx|nav.update(cx,|nav,cx|{
            let changed=nav.set_route_title(scope,title);
            let suggested=nav.set_route_suggestions(scope,&query,suggestions);
            if changed||suggested{cx.notify();}
        }));
    }

    fn current_sections_layout(
        &self,
        cx: &App,
    ) -> (
        f32,
        f32,
        hero_layout::ArtistHeroLayout,
        album_sections::SectionsLayout,
    ) {
        let (page_w, page_h) = self.measured_size.unwrap_or((
            hero_layout::FALLBACK_PAGE_WIDTH,
            hero_layout::FALLBACK_PAGE_HEIGHT,
        ));
        let scroll_offset =
            hero_layout::scroll_offset_from_handle_y(self.scroll_handle.offset().y.into());
        let visual = self.visual.read(cx);
        let artist_artwork_ready = visual.is_portrait_ready();
        let signature_ready = visual.is_signature_ready();
        let raw_aspect = visual.aspect();
        let effective_aspect = if artist_artwork_ready {
            // Cap expanded hero height to <= 56% of viewport height so album
            // tracks stay immediately visible on ultrawide displays.
            let max_hero_h = (page_h * 0.56).max(hero_layout::EXPANDED_HEIGHT_MIN);
            let min_aspect_for_cap = if max_hero_h > 0.0 {
                page_w / max_hero_h
            } else {
                raw_aspect
            };
            raw_aspect.max(min_aspect_for_cap)
        } else {
            hero_layout::DEFAULT_ARTIST_IMAGE_ASPECT
        };
        let hero_metrics = hero_layout::compute_artist_hero_layout(hero_layout::ArtistHeroInput {
            page_width: page_w,
            page_height: page_h,
            scroll_offset,
            artist_artwork_ready,
            artist_image_aspect: effective_aspect,
            signature_ready,
        });
        let section_counts: Vec<usize> = self
            .album_groups
            .iter()
            .map(|group| group.deduped_indices.len())
            .collect();
        let show_utility_bar = !self.all_tracks.is_empty();
        let sections_layout = album_sections::compute_sections_layout(
            page_w,
            hero_metrics.expanded_height,
            show_utility_bar,
            &section_counts,
        );
        (page_w, page_h, hero_metrics, sections_layout)
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (_, page_h, hero_metrics, sections_layout) = self.current_sections_layout(cx);
        let mut visual_order: Vec<(usize, usize, usize)> =
            Vec::with_capacity(self.deduped_tracks.len());
        for (section_index, group) in self.album_groups.iter().enumerate() {
            for (local_index, &deduped_idx) in group.deduped_indices.iter().enumerate() {
                visual_order.push((section_index, local_index, deduped_idx));
            }
        }
        let ordered_ids: Vec<i64> = visual_order
            .iter()
            .map(|&(_, _, deduped_idx)| self.deduped_tracks[deduped_idx].id)
            .collect();

        let mods = ev.keystroke.modifiers;
        let ctrl = is_primary_modifier(mods.control, mods.platform);
        let shift = mods.shift;
        let alt = mods.alt;

        if ctrl && !shift && !alt && ev.keystroke.key.eq_ignore_ascii_case("a") {
            self.selection.update(cx, |sel, cx| {
                if sel.select_all(&ordered_ids) {
                    cx.notify();
                }
            });
            window.prevent_default();
            cx.stop_propagation();
            return;
        }

        if ev.keystroke.key == "escape" && !mods.modified() {
            let cleared = self.selection.update(cx, |sel, cx| {
                let c = sel.clear();
                if c {
                    cx.notify();
                }
                c
            });
            if cleared {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }

        let current_visual_pos = self.selection.read(cx).focus_index(&ordered_ids);

        let Some(action) = album_sections::resolve_grid_nav_action(
            &ev.keystroke.key,
            ctrl || alt,
            current_visual_pos,
            &sections_layout,
            page_h,
        ) else {
            return;
        };

        // Consume handled navigation/Enter keys so Enter plays the selected track
        // rather than bubbling a synthetic Keyboard ClickEvent to parent views.
        window.prevent_default();
        cx.stop_propagation();

        match action {
            GridNavAction::MoveTo(next_pos) => {
                if let Some(&(section_index, local_index, _)) = visual_order.get(next_pos) {
                    self.selection.update(cx, |sel, cx| {
                        if sel.navigate(next_pos, shift, &ordered_ids) {
                            cx.notify();
                        }
                    });
                    if let Some(section_box) = sections_layout.sections.get(section_index) {
                        let (_, item_y) = album_sections::compute_cell_origin(
                            &sections_layout,
                            section_box,
                            local_index,
                        );
                        let scroll_offset = hero_layout::scroll_offset_from_handle_y(
                            self.scroll_handle.offset().y.into(),
                        );
                        let max_scroll: f32 = self.scroll_handle.max_offset().y.max(px(0.0)).into();
                        if let Some(target_offset) = album_sections::scroll_target_for_rect(
                            scroll_offset,
                            (page_h-meliora_ui_core::navigation::FLOATING_ISLAND_SCROLL_CLEARANCE)
                                .max(hero_metrics.hero_height),
                            hero_metrics.hero_height,
                            item_y,
                            sections_layout.cell_metrics.row_height,
                            max_scroll,
                        ) {
                            self.scroll_handle
                                .set_offset(point(px(0.0), px(-target_offset)));
                            cx.notify();
                        }
                    }
                }
            }
            GridNavAction::ActivateSelected => {
                if !shift
                    && let Some(pos) = current_visual_pos
                    && let Some(&(_, _, deduped_idx)) = visual_order.get(pos)
                    && self
                        .deduped_tracks_available
                        .get(deduped_idx)
                        .copied()
                        .unwrap_or(false)
                {
                    let track = self.deduped_tracks[deduped_idx].clone();
                    play_from_track_listing(cx, &track, None, Some(self.deduped_tracks.clone()));
                }
            }
        }
    }
}

impl Render for ArtistDetailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_subscriptions.is_empty() {
            let focused_entity = self.list_focused.clone();
            let on_focus = cx.on_focus(&self.focus_handle, window, move |_, _, cx| {
                focused_entity.update(cx, |v, cx| {
                    if !*v {
                        *v = true;
                        cx.notify();
                    }
                });
            });
            let focused_entity = self.list_focused.clone();
            let on_blur = cx.on_blur(&self.focus_handle, window, move |_, _, cx| {
                focused_entity.update(cx, |v, cx| {
                    if *v {
                        *v = false;
                        cx.notify();
                    }
                });
            });
            self.focus_subscriptions.push(on_focus);
            self.focus_subscriptions.push(on_blur);
        }

        let theme = cx.global::<Theme>().clone();
        let scroll_handle = self.scroll_handle.clone();
        let nav_model = self.nav_model.clone();
        let two_column = cx
            .global::<meliora_settings::SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .two_column_library;

        let is_playing =
            cx.global::<PlaybackInfo>().playback_state.read(cx) == &PlaybackState::Playing;
        let current_path = cx
            .global::<PlaybackInfo>()
            .current_track
            .read(cx)
            .as_ref()
            .map(|current| current.get_path().as_path());

        let current_track_in_artist = contains_current_track(
            current_path,
            &self.all_tracks,
            &self.all_tracks_available,
        );
        let has_available_artist_tracks = self.all_tracks_available.iter().any(|&a| a);

        let (_page_w, page_h, hero_metrics, sections_layout) = self.current_sections_layout(cx);
        let scroll_offset =
            hero_layout::scroll_offset_from_handle_y(scroll_handle.offset().y.into());
        self.last_scroll_offset.set(scroll_offset);
        self.pending_scroll_sync.set(false);

        let raw_artist_name = self.artist_name.as_ref().map(|name| name.0.as_ref());
        let display_name: SharedString = if !self.loaded {
            SharedString::default()
        } else if raw_artist_name.is_some_and(|name| !name.trim().is_empty()) {
            SharedString::from(
                hero_layout::resolve_artist_display_name(true, raw_artist_name).to_owned(),
            )
        } else {
            tr!("ARTIST_GRID_UNKNOWN").into()
        };

        let cover_source = self.all_tracks.first().and_then(|track| {
            hero_layout::select_artist_fallback_cover(track.album_id, Some(track.id))
        });
        let editorial_portrait = self.visual.read(cx).portrait();
        let signature_image = self.visual.read(cx).signature();
        let viewport = window.viewport_size();
        let win_w = f32::from(viewport.width).max(1.0);
        let win_h = f32::from(viewport.height).max(1.0);
        let sidebar_w =
            f32::from(*cx.global::<crate::ui::models::Models>().animated_sidebar_width.read(cx));
        let toolbar_h = super::sidebar::listenfree_navigation::TOOLBAR_HEIGHT;
        let full_hero_fraction =
            ((toolbar_h + hero_metrics.expanded_height) / win_h).clamp(0.24, 0.78);
        if self.measured_size.is_some() {
            self.backdrop.update(cx, |backdrop, cx| {
                backdrop.refresh(
                    editorial_portrait,
                    cover_source,
                    full_hero_fraction,
                    win_w,
                    win_h,
                    cx,
                )
            });
        }
        let artwork_field = self.backdrop.read(cx).image();
        let publish_key = (
            artwork_field.as_ref().map(|f| f.id),
            win_w.round() as u32,
            win_h.round() as u32,
        );
        if self.last_published_backdrop != Some(publish_key) {
            self.last_published_backdrop = Some(publish_key);
            let artist_id = self.artist_id;
            let frame = artwork_field.clone();
            cx.defer(move |cx| {
                artist_backdrop::publish(artist_id, frame, win_w, win_h, cx);
            });
        }
        let needs_mask=scroll_offset>hero_metrics.expanded_height-hero_metrics.hero_height+0.5;
        let scale=window.scale_factor();
        let has_all_tracks = !self.all_tracks.is_empty();
        let all_tracks_for_hero = self.all_tracks.clone();
        let hero_queue_provider: listenfree_hero::TrackListingProvider =
            Rc::new(move |_cx| queue_items_from_tracks(&all_tracks_for_hero));
        let utility_queue_provider = hero_queue_provider.clone();

        // Compute buffered visible sections and row windows (`cacheBuffer: 220`).
        let visible_slices = album_sections::compute_visible_sections(
            &sections_layout,
            scroll_offset,
            page_h,
            album_sections::CACHE_BUFFER_PX,
        );

        let mut visible_cell_keys = HashSet::new();
        for slice in &visible_slices {
            if let Some(group) = self.album_groups.get(slice.section_index) {
                let start = slice.row_start * sections_layout.columns;
                let end =
                    (slice.row_end * sections_layout.columns).min(group.deduped_indices.len());
                for &deduped_idx in &group.deduped_indices[start.min(end)..end] {
                    visible_cell_keys.insert(deduped_idx);
                }
            }
        }

        let focus_key = self
            .selection
            .read(cx)
            .focus()
            .and_then(|sel_id| self.deduped_tracks.iter().position(|t| t.id == *sel_id));
        let cached_keys: Vec<usize> = self.track_cell_views.read(cx).keys().copied().collect();
        let keys_to_prune = album_sections::select_cell_cache_keys_to_prune(
            &cached_keys,
            &visible_cell_keys,
            album_sections::MAX_CACHED_TRACK_CELLS,
            focus_key,
        );
        if !keys_to_prune.is_empty() {
            self.track_cell_views.update(cx, |views, _| {
                for key in keys_to_prune {
                    views.remove(&key);
                }
            });
        }

        // Build only visible section surfaces, headers, and row-sliced TrackCell entities.
        let mut canvas_children: Vec<AnyElement> = Vec::new();
        if has_all_tracks {
            canvas_children.push(
                div()
                    .id("artist-all-tracks-utility-bar")
                    .absolute()
                    .left(px(sections_layout.surface_x))
                    .top(px(sections_layout.utility_bar_y))
                    .w(px(sections_layout.surface_width))
                    .h(px(sections_layout.utility_bar_height))
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(listenfree_hero::render_all_tracks_utility_buttons(
                        has_available_artist_tracks,
                        utility_queue_provider,
                    ))
                    .into_any_element(),
            );
        }

        let columns = sections_layout.columns.max(1);
        for slice in &visible_slices {
            let Some(group) = self.album_groups.get(slice.section_index) else {
                continue;
            };
            let Some(section_box) = sections_layout.sections.get(slice.section_index) else {
                continue;
            };

            canvas_children.push(listenfree_album_sections::render_section_surface(
                slice.section_index,
                section_box,
                &sections_layout,
            ));

            if slice.header_visible {
                canvas_children.push(listenfree_album_sections::render_section_header(
                    slice.section_index,
                    group,
                    section_box,
                    &sections_layout,
                    nav_model.clone(),
                    window,
                ));
            }

            let local_start = slice.row_start * columns;
            let local_end = (slice.row_end * columns).min(group.deduped_indices.len());
            for local_index in local_start.min(local_end)..local_end {
                let deduped_idx = group.deduped_indices[local_index];
                let cached = self.track_cell_views.read(cx).get(&deduped_idx).cloned();
                let cell = match cached {
                    Some(existing) => existing,
                    None => {
                        let created = ArtistTrackCell::new(
                            cx,
                            self.deduped_tracks[deduped_idx].clone(),
                            local_index,
                            group.title.as_ref(),
                            self.deduped_tracks.clone(),
                            self.visual_tracks.clone(),
                            self.selection.clone(),
                            self.list_focused.clone(),
                            self.focus_handle.clone(),
                            self.cell_layout.clone(),
                        );
                        self.track_cell_views.update(cx, |views, _| {
                            views.insert(deduped_idx, created.clone());
                        });
                        created
                    }
                };
                let (cell_x, cell_y) =
                    album_sections::compute_cell_origin(&sections_layout, section_box, local_index);
                canvas_children.push(
                    div()
                        .absolute()
                        .left(px(cell_x))
                        .top(px(cell_y))
                        .w(px(sections_layout.cell_width))
                        .h(px(sections_layout.cell_metrics.row_height))
                        .child(cell)
                        .into_any_element(),
                );
            }
        }

        let view_weak = cx.entity().downgrade();
        let pending_size = self.pending_measured_size.clone();
        let prev_size = self.measured_size;
        let bounds_probe = div().absolute().inset_0().child(
            canvas(
                |bounds, _, _| {
                    let width: f32 = bounds.size.width.into();
                    let height: f32 = bounds.size.height.into();
                    (width, height)
                },
                move |_, (width, height), _, cx| {
                    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
                        return;
                    }
                    let same_as_prev = prev_size.is_some_and(|(pw, ph)| {
                        (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5
                    });
                    if same_as_prev {
                        return;
                    }
                    let same_as_pending = pending_size.get().is_some_and(|(pw, ph)| {
                        (width - pw).abs() <= 0.5 && (height - ph).abs() <= 0.5
                    });
                    if same_as_pending {
                        return;
                    }
                    pending_size.set(Some((width, height)));
                    let weak = view_weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_measured_size(width, height, cx);
                        });
                    });
                },
            )
            .size_full(),
        );

        let rendered_scroll_offset = scroll_offset;
        let scroll_sync_handle = scroll_handle.clone();
        let pending_sync = self.pending_scroll_sync.clone();
        let sync_weak = cx.entity().downgrade();
        let scroll_sync_probe = div().absolute().inset_0().child(
            canvas(
                move |_, _, _| {
                    hero_layout::scroll_offset_from_handle_y(scroll_sync_handle.offset().y.into())
                },
                move |_, actual_offset, _, cx| {
                    if (actual_offset - rendered_scroll_offset).abs() <= 0.5 || pending_sync.get() {
                        return;
                    }
                    pending_sync.set(true);
                    let weak = sync_weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.pending_scroll_sync.set(false);
                            cx.notify();
                        });
                    });
                },
            )
            .size_full(),
        );

        let restore_scroll_probe = (self.loaded
            && self.measured_size.is_some()
            && self.pending_scroll_restore.is_some())
        .then(|| {
            let weak = cx.entity().downgrade();
            div().absolute().inset_0().child(
                canvas(
                    |_, _, _| (),
                    move |_, (), _, cx| {
                        let weak = weak.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(y) = this.pending_scroll_restore.take() {
                                    let max: f32 =
                                        this.scroll_handle.max_offset().y.max(px(0.)).into();
                                    this.scroll_handle
                                        .set_offset(point(px(0.), px(y.clamp(-max, 0.))));
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .size_full(),
            )
        });

        let sticky_hero = listenfree_hero::render_artist_sticky_hero(
            listenfree_hero::ArtistHeroProps {
                artist_id: self.artist_id,
                favorite_host:self.favorite_host.clone(),
                favorite_tracks:self.all_tracks.clone(),
                favorite_ready:self.loaded&&self.artist_id>0,
                display_name,
                signature_image,
                cover_source,
                has_available_tracks: has_available_artist_tracks,
                current_track_in_artist,
                is_playing,
                two_column,
                metrics: hero_metrics,
                scroll_handle: scroll_handle.clone(),
                queue_provider: hero_queue_provider,
            },
            &theme,
            window,
            cx,
        );

        // Full-window ArtistWindowBackdrop is painted behind Header, Sidebar,
        // and Content by MainWindow; keep ArtistDetailView's root transparent
        // so the unified portrait & ambient field shine seamlessly edge-to-edge.
        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .w_full()
                    .h_full()
                    .min_h(px(0.0))
                    .relative()
                    .overflow_hidden()
                    .child(bounds_probe)
                    .child(scroll_sync_probe)
                    .child(
                        div()
                            .image_cache(meliora_cache(
                                ("artist_album_sections", self.artist_id as u64),
                                128,
                            ))
                            .id("artist-detail-view")
                            .track_focus(&self.focus_handle)
                            .on_key_down(cx.listener(Self::handle_key_down))
                            .on_action(cx.listener(|this, _: &super::EscapeBack, _, cx| {
                                let cleared = this.selection.update(cx, |sel, cx| {
                                    let c = sel.clear();
                                    if c {
                                        cx.notify();
                                    }
                                    c
                                });
                                if cleared {
                                    cx.stop_propagation();
                                } else {
                                    cx.propagate();
                                }
                            }))
                            .overflow_y_scroll()
                            .track_scroll(&scroll_handle)
                            .w_full()
                            .h_full()
                            .min_h(px(0.0))
                            .flex_shrink(1.0)
                            .overflow_x_hidden()
                            .child(
                                div()
                                    .id("artist-album-sections-canvas")
                                    .relative()
                                    .w_full()
                                    .h(px(sections_layout.total_height
                                        + (meliora_ui_core::navigation::FLOATING_ISLAND_SCROLL_CLEARANCE
                                            - album_sections::SECTION_FOOTER_HEIGHT).max(0.)))
                                    .flex_shrink_0()
                                    .children(canvas_children),
                            ),
                    )
                    .when_some(restore_scroll_probe, |this, probe| this.child(probe))
                    .when(needs_mask, |d| {
                        d.child(artist_backdrop::render_mask(
                            artwork_field,
                            hero_metrics.hero_height,
                            page_h,
                            win_w,
                            win_h,
                            sidebar_w,
                            toolbar_h,
                            scale,
                        ))
                    })
                    .child(sticky_hero)
                    .when(self.loaded&&!self.route_query.is_empty()&&self.deduped_tracks.is_empty(),|d|{
                        let lang=&cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language;
                        d.child(div().absolute().inset_0().flex().items_center().justify_center()
                            .text_size(px(14.)).text_color(rgb(0xbdc6cd)).child(
                                if lang.is_empty()||lang.starts_with("zh") {"未找到相关歌曲"}else{"No matching songs"}))
                    })
                    .child(
                        floating_scrollbar("artist_detail_scrollbar", scroll_handle).right(px(4.0)),
                    ),
            )
    }
}

#[cfg(test)]
mod route_filter_tests {
    use super::{artist_filter_index,remap_filtered_groups,ArtistAlbumGroup,SectionKey};
    use meliora_library::types::{DBString,Track};
    use gpui::SharedString;
    fn track(id:i64,title:&str,album:i64)->Track{
        Track{id,title:DBString::from(title),album_id:Some(album),track_number:None,disc_number:None,
            duration:100,location:std::path::PathBuf::from(format!("/synthetic/{id}.flac")),
            artist_names:Some(DBString::from("Synthetic Artist")),disc_subtitle:None}
    }
    #[test]
    fn filtered_artist_groups_remap_only_matching_visible_tracks_and_keep_album_identity(){
        let tracks=vec![track(5,"Song A",1),track(9,"Other",1),track(3,"Song B",2)];
        let groups=vec![
            ArtistAlbumGroup{key:SectionKey::Album(1),title:Some(SharedString::from("Collection")),
                album:None,cover_track_id:Some(5),deduped_indices:vec![0,1]},
            ArtistAlbumGroup{key:SectionKey::Album(2),title:Some(SharedString::from("Collection")),
                album:None,cover_track_id:Some(3),deduped_indices:vec![2]},
        ];
        let index=artist_filter_index(&tracks,&groups,"Artist");
        let (selected,suggestions)=index.select(&[0usize,1,2],|i|Some(tracks[*i].id),"song");
        assert_eq!(selected,vec![0,2]);assert_eq!(suggestions,vec!["Song A","Song B"]);
        let filtered=remap_filtered_groups(&groups,&selected,&tracks);
        assert_eq!(filtered.len(),2);
        assert_eq!(filtered[0].deduped_indices,vec![0]);assert_eq!(filtered[1].deduped_indices,vec![1]);
        assert_eq!(filtered[1].cover_track_id,Some(3));
        let (selected,_)=index.select(&[0usize,1,2],|i|Some(tracks[*i].id),"other synthetic artist");
        let only=remap_filtered_groups(&groups,&selected,&tracks);
        assert_eq!(only.len(),1);assert_eq!(only[0].cover_track_id,Some(9));assert_eq!(only[0].deduped_indices,vec![0]);
    }
}
