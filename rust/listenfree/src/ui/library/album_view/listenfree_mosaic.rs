//! Formal GPUI product component for ListenFree's original `AlbumMosaicPage`
//! (`appearance.albumLayout = "Mosaic"`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/AlbumMosaicPage.qml` (lines 1-251)
//! - `src/qmlbridge/album_mosaic_model.h` (lines 1-121)
//! - `music_player_desktop/AppShell.qml` (lines 130-149, 807-848)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 41, 76-114)
//! - `music_player_desktop/components/SongRow.qml` (lines 31-149)
//! - `music_player_desktop/components/RoundIconButton.qml` (lines 15-53, 120-130)
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 1-33)
//! - `music_player_desktop/components/ContextMenu.qml` (lines 13, 59-68, 74-150)
//! - `music_player_desktop/pages/SettingsPage.qml` (line 848)
//! - `music_player_desktop/translations/en_US.json`
//!
//! Integration boundaries & honest differences:
//! - **Controlled widget (no SQLite, networking, routing, or settings writes)**:
//!   hosts inject [`MosaicSnapshot`], [`MosaicTrackSnapshot`], [`MosaicConfig`],
//!   and initial/controlled camera pan, and handle [`MosaicEvent`] via
//!   `set_on_event`. Does not edit `album_view.rs`, `Cargo.toml`, or global state.
//! - **Stable ID & request-token contract**: selection, tracks snapshots, render-time
//!   row/tile/menu bindings, and events are keyed strictly by stable `album_id` /
//!   `track_id`, `generation`, and a unique per-selection `request_token` rather than
//!   title/artist strings or raw row indices. `selected_album()` resolves in O(1) via
//!   `selection.album_index` verified against `album_id`.
//! - **No network cover fetches**: `http(s)://` / `image://` URIs fall back to the
//!   placeholder surface; local DB albums reuse `ManagedImageKey::Album(id)`,
//!   local paths use `ManagedImageKey::track_file`, and `!db://` / `!bundled:`
//!   internal assets use `gpui::img`.
//! - **Tile cache strategy**: wall tiles decode at `thumb_max(320)` and switch to
//!   `.uncached()` when `albums.len() > 16` (matching QML `cache: false` on large
//!   walls without thrashing `ManagedImage`'s 16-slot global LRU); smaller
//!   libraries share decoded tiles across repeating modulo slots.
//! - **Static overlay surfaces (NOT live Liquid Glass)**: the context menu uses
//!   the exact QML surface/border/shadow colors without claiming live backdrop
//!   refraction; Dot integrates shared glass backdrop layers in `AppShell`.
//! - **Cursor & title clamp**: GPUI CE OpenHand/ClosedHand and 2-line clamp follow the original QML.
//! - **Zero idle redraws**: `window.request_animation_frame()` is called only
//!   while camera pan, expansion/collapse, or round-button scale animators run.
//! - **Full-window overlay coordinate assumption**: mirrors `AppShell.qml:809`
//!   (`anchors.fill: parent`) when clamping right-click `SongContextMenu` bounds.

pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;

use std::{path::Path, rc::Rc, time::Instant};

use gpui::{
    AnyElement, App, AppContext, Context, StyledImage, ClickEvent, CursorStyle, ElementId, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ObjectFit, ParentElement, Render, ScrollWheelEvent, SharedString, StatefulInteractiveElement,
    Styled, UniformListScrollHandle, Window, div, img, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder, px, rgb, rgba, uniform_list,
};

use crate::ui::components::{
    icons::{LISTENFREE_HEART, LISTENFREE_HEART_FILLED, LISTENFREE_MUSIC, LISTENFREE_PLAY, icon},
    managed_image::{ManagedImageKey, managed_image},
    tooltip::build_tooltip,
};

use self::layout::{CoverTarget, MosaicPalette, MosaicStrings};
pub use self::layout::{MosaicLocale, MosaicTrackCommand};
pub use self::model::{
    EasingKind, MosaicAlbumItem, MosaicConfig, MosaicContextMenuState, MosaicDragState,
    MosaicEvent, MosaicSelection, MosaicSnapshot, MosaicState, MosaicTile, MosaicTileBinding,
    MosaicTileDiff, MosaicTileModel, MosaicTrackBinding, MosaicTrackItem, MosaicTrackSnapshot,
    ProjectedTile, ValueAnimator,
};

// Byte-identical original ListenFree QML SVG icons bundled in `assets/icons/`.
const LISTENFREE_CLOSE: &str = "!bundled:icons/listenfree-close.svg";
const LISTENFREE_DOWNLOAD: &str = "!bundled:icons/listenfree-download.svg";
const LISTENFREE_PLAY_NEXT: &str = "!bundled:icons/listenfree-playNext.svg";

/// Threshold above which wall tiles opt out of the global 16-slot `RENDER_CACHE`
/// so panning large libraries matches `AlbumMosaicPage.qml:127` (`cache: false`).
const WALL_TILE_SHARED_CACHE_LIMIT: usize = 16;

/// Event callback wrapped in `Rc` and always invoked via `cx.defer` so hosts can
/// safely call `mosaic.update(...)` or mutate sibling entities without re-entrancy panics.
pub type MosaicEventHandler = Rc<dyn Fn(MosaicEvent, &mut App) + 'static>;

fn render_placeholder(glyph_size: f32, bg_rgb: u32, glyph_rgba: u32) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .bg(rgb(bg_rgb))
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(glyph_size))
                .text_color(rgba(glyph_rgba)),
        )
}

fn render_cover_layer(
    element_id: ElementId,
    target: CoverTarget,
    thumb_px: u32,
    uncached: bool,
) -> Option<AnyElement> {
    match target {
        CoverTarget::None => None,
        CoverTarget::LibraryAlbum(album_id) => {
            let mut el = managed_image(element_id, ManagedImageKey::Album(album_id))
                .size_full()
                .thumb_max(thumb_px)
                .object_fit(ObjectFit::Cover);
            if uncached {
                el = el.uncached();
            }
            Some(el.into_any_element())
        }
        CoverTarget::LocalFile(path) => {
            let mut el = managed_image(element_id, ManagedImageKey::track_file(Path::new(&path)))
                .size_full()
                .thumb_max(thumb_px)
                .object_fit(ObjectFit::Cover);
            if uncached {
                el = el.uncached();
            }
            Some(el.into_any_element())
        }
        CoverTarget::AssetUri(uri) => Some(
            img(SharedString::from(uri))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
        ),
    }
}

/// Faithful 3-stop vertical gradient built from two contiguous GPUI 2-stop bands.
fn three_stop_vertical_scrim(
    mid_stop: f32,
    top_rgba: u32,
    mid_rgba: u32,
    bottom_rgba: u32,
) -> impl IntoElement {
    let top_pct = (mid_stop.clamp(0.0, 1.0)) * 100.0;
    let bottom_pct = 100.0 - top_pct;
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .flex_basis(px(0.0))
                .flex_grow(top_pct)
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(top_rgba), 0.0),
                    linear_color_stop(rgba(mid_rgba), 1.0),
                )),
        )
        .child(
            div()
                .w_full()
                .flex_basis(px(0.0))
                .flex_grow(bottom_pct)
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(mid_rgba), 0.0),
                    linear_color_stop(rgba(bottom_rgba), 1.0),
                )),
        )
}

#[derive(Clone, Copy, Debug)]
struct ButtonScaleState {
    hovered: bool,
    pressed: bool,
    anim: ValueAnimator,
}

impl Default for ButtonScaleState {
    fn default() -> Self {
        Self {
            hovered: false,
            pressed: false,
            anim: ValueAnimator::new(
                layout::ROUND_BUTTON_SCALE_REST as f64,
                EasingKind::RoundButtonBezier,
            ),
        }
    }
}

impl ButtonScaleState {
    fn retarget(&mut self, now_ms: f64, cfg: MosaicConfig) {
        let target = if self.pressed {
            layout::ROUND_BUTTON_SCALE_PRESSED
        } else if self.hovered {
            layout::ROUND_BUTTON_SCALE_HOVER
        } else {
            layout::ROUND_BUTTON_SCALE_REST
        } as f64;
        self.anim.animate_to(
            target,
            now_ms,
            layout::ROUND_BUTTON_SCALE_BASE_MS,
            cfg.motion_enabled,
            cfg.bright_motion_style,
            cfg.reduced_motion,
        );
    }
}

/// Formal controlled GPUI view for ListenFree's `AlbumMosaicPage`.
pub struct ListenFreeAlbumMosaic {
    id: ElementId,
    state: MosaicState,
    viewport_override: Option<(f64, f64)>,
    focus_handle: FocusHandle,
    tracks_scroll_handle: UniformListScrollHandle,
    last_scroll_reset_serial: u64,
    origin_instant: Instant,
    play_all_btn: ButtonScaleState,
    close_btn: ButtonScaleState,
    on_event: Option<MosaicEventHandler>,
    destructive_commands_available: bool,
}

impl ListenFreeAlbumMosaic {
    pub fn new(
        snapshot: MosaicSnapshot,
        config: MosaicConfig,
        initial_pan_x: f64,
        initial_pan_y: f64,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = MosaicState::new(snapshot, config, initial_pan_x, initial_pan_y);
        let last_scroll_reset_serial = state.tracks_scroll_reset_serial();
        Self {
            id: ElementId::Name(SharedString::from("listenfree-album-mosaic")),
            state,
            viewport_override: None,
            focus_handle: cx.focus_handle(),
            tracks_scroll_handle: UniformListScrollHandle::new(),
            last_scroll_reset_serial,
            origin_instant: Instant::now(),
            play_all_btn: ButtonScaleState::default(),
            close_btn: ButtonScaleState::default(),
            on_event: None,
            destructive_commands_available: true,
        }
    }

    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn set_destructive_commands_available(&mut self, available: bool) { self.destructive_commands_available = available; }

    pub fn set_on_event(&mut self, handler: MosaicEventHandler) {
        self.on_event = Some(handler);
    }

    /// Overrides the viewport dimensions used for culling and camera math.
    /// Pass `None` to track `window.viewport_size()`.
    pub fn set_viewport_override(&mut self, size: Option<(f64, f64)>, cx: &mut Context<Self>) {
        if self.viewport_override != size {
            self.viewport_override = size;
            cx.notify();
        }
    }

    pub fn state(&self) -> &MosaicState {
        &self.state
    }

    pub fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub fn sync_snapshot(&mut self, snapshot: MosaicSnapshot, cx: &mut Context<Self>) {
        let events = self.state.sync_snapshot(snapshot);
        self.sync_scroll_reset();
        self.emit_events(events, cx);
        cx.notify();
    }

    pub fn sync_tracks(&mut self, tracks: MosaicTrackSnapshot, cx: &mut Context<Self>) {
        if self.state.sync_tracks(tracks) {
            cx.notify();
        }
    }

    pub fn sync_config(&mut self, config: MosaicConfig, cx: &mut Context<Self>) {
        let events = self.state.sync_config(config);
        if !config.motion_active() {
            self.play_all_btn.anim.snap(if self.play_all_btn.pressed {
                layout::ROUND_BUTTON_SCALE_PRESSED
            } else if self.play_all_btn.hovered {
                layout::ROUND_BUTTON_SCALE_HOVER
            } else {
                layout::ROUND_BUTTON_SCALE_REST
            } as f64);
            self.close_btn.anim.snap(if self.close_btn.pressed {
                layout::ROUND_BUTTON_SCALE_PRESSED
            } else if self.close_btn.hovered {
                layout::ROUND_BUTTON_SCALE_HOVER
            } else {
                layout::ROUND_BUTTON_SCALE_REST
            } as f64);
        }
        self.sync_scroll_reset();
        self.emit_events(events, cx);
        cx.notify();
    }

    pub fn set_camera(&mut self, pan_x: f64, pan_y: f64, cx: &mut Context<Self>) {
        if self.state.set_camera(pan_x, pan_y) {
            cx.notify();
        }
    }

    pub fn close_top(&mut self, cx: &mut Context<Self>) -> bool {
        let (handled, events) = self.state.handle_escape(self.now_ms());
        if handled {
            self.sync_scroll_reset();
            self.emit_events(events,cx);
            cx.notify();
        }
        handled
    }

    pub fn close_album(&mut self, cx: &mut Context<Self>) {
        let events = self.state.close_album(self.now_ms());
        self.sync_scroll_reset();
        self.emit_events(events, cx);
        cx.notify();
    }

    fn now_ms(&self) -> f64 {
        self.origin_instant.elapsed().as_secs_f64() * 1000.0
    }

    fn sync_scroll_reset(&mut self) {
        let serial = self.state.tracks_scroll_reset_serial();
        if serial != self.last_scroll_reset_serial {
            self.last_scroll_reset_serial = serial;
            self.tracks_scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(0.0)));
        }
    }

    fn emit_events(&self, events: Vec<MosaicEvent>, cx: &mut Context<Self>) {
        if events.is_empty() {
            return;
        }
        let Some(handler) = self.on_event.clone() else {
            return;
        };
        cx.defer(move |cx| {
            for event in events {
                handler(event, cx);
            }
        });
    }

    fn emit_one(&self, event: Option<MosaicEvent>, cx: &mut Context<Self>) {
        if let Some(ev) = event
            && let Some(handler) = self.on_event.clone()
        {
            cx.defer(move |cx| handler(ev, cx));
        }
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mods = &ev.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform || mods.shift {
            return;
        }
        if ev.keystroke.key.as_str() == "escape" {
            let (handled, events) = self.state.handle_escape(self.now_ms());
            if handled {
                self.sync_scroll_reset();
                self.emit_events(events, cx);
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }
        }
    }

    fn render_tile(
        &self,
        tile: &ProjectedTile,
        album: &MosaicAlbumItem,
        palette: MosaicPalette,
        strings: MosaicStrings,
        uncached_wall: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_hovered = self.state.hovered_tile_key() == Some(tile.key.as_str());
        let title: SharedString = if album.title.is_empty() {
            SharedString::new_static(strings.unknown_album)
        } else {
            SharedString::from(album.title.clone())
        };
        let artist: SharedString = SharedString::from(album.artist.clone());
        let cover_target = layout::resolve_cover_target(
            album.album_id,
            album.cover_uri.as_deref(),
            album.request_artwork,
        );
        let cover_id = ElementId::Name(SharedString::from(format!("mosaic-art:{}", tile.key)));
        let tile_id = ElementId::Name(SharedString::from(format!("mosaic-tile:{}", tile.key)));
        let cover_el = render_cover_layer(
            cover_id,
            cover_target,
            layout::MOSAIC_COVER_DECODE_PX,
            uncached_wall,
        );
        let glyph_size = 30.0_f32
            .min(tile.screen_rect.width.min(tile.screen_rect.height) * 0.5)
            .max(0.0);
        let hover_key = tile.key.clone();
        let hover_key_out = tile.key.clone();
        let tile_binding = MosaicTileBinding {
            tile_key: tile.key.clone(),
            album_id: album.album_id,
            generation: self.state.snapshot().generation,
        };
        let is_selected = tile.is_selected;

        div()
            .id(tile_id)
            .absolute()
            .left(px(tile.screen_rect.x))
            .top(px(tile.screen_rect.y))
            .w(px(tile.screen_rect.width.max(0.0)))
            .h(px(tile.screen_rect.height.max(0.0)))
            .bg(rgb(palette.tile_bg_rgb))
            .overflow_hidden()
            .cursor(if self.state.drag().is_active() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    if this.state.hovered_tile_key() != Some(hover_key.as_str()) {
                        this.state.set_hovered_tile(Some(hover_key.clone()));
                        cx.notify();
                    }
                } else if this.state.hovered_tile_key() == Some(hover_key_out.as_str()) {
                    this.state.set_hovered_tile(None);
                    cx.notify();
                }
            }))
            .when(!is_selected, |this| {
                this.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    // GPUI may dispatch the tile click before the ancestor's
                    // mouse-up listener. Reject the gesture from its actual
                    // press/release coordinates as well as the drag state.
                    if let ClickEvent::Mouse(event) = event {
                        let delta = event.up.position - event.down.position;
                        if layout::exceeds_drag_threshold(f64::from(f32::from(delta.x)), f64::from(f32::from(delta.y))) {
                            this.state.end_wall_press();
                            cx.notify();
                            return;
                        }
                    }
                    let events = this.state.click_tile_bound(&tile_binding, this.now_ms());
                    this.sync_scroll_reset();
                    this.emit_events(events, cx);
                    if this.state.selection().is_some() {
                        this.focus_handle.focus(window, cx);
                    }
                    cx.notify();
                }))
            })
            .child(render_placeholder(
                glyph_size,
                palette.tile_bg_rgb,
                palette.placeholder_glyph_rgba,
            ))
            .when_some(cover_el, |this, el| {
                this.child(div().absolute().inset_0().child(el))
            })
            .child(three_stop_vertical_scrim(
                layout::TILE_SCRIM_MID_STOP,
                palette.tile_scrim_top_rgba,
                palette.tile_scrim_mid_rgba,
                palette.tile_scrim_bottom_rgba,
            ))
            .when(tile.label_visible, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(layout::TILE_TEXT_INSET))
                        .right(px(layout::TILE_TEXT_INSET))
                        .bottom(px(layout::TILE_TEXT_INSET))
                        .opacity(tile.label_opacity)
                        .flex()
                        .flex_col()
                        .gap(px(layout::TILE_TEXT_SPACING))
                        .child(
                            div()
                                .w_full()
                                .max_h(px(layout::TILE_TITLE_LINE_HEIGHT * 2.0))
                                .whitespace_normal()
                                .line_clamp(2)
                                .text_ellipsis()
                                .line_height(px(layout::TILE_TITLE_LINE_HEIGHT))
                                .text_size(px(layout::TILE_TITLE_FONT_SIZE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(palette.tile_title_rgb))
                                .when(cfg!(target_os = "windows"), |el| {
                                    el.font_family(layout::FONT_FAMILY_WINDOWS)
                                })
                                .child(title),
                        )
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::TILE_ARTIST_FONT_SIZE))
                                .text_color(rgb(palette.tile_artist_rgb))
                                .when(cfg!(target_os = "windows"), |el| {
                                    el.font_family(layout::FONT_FAMILY_WINDOWS)
                                })
                                .child(artist),
                        ),
                )
            })
            .when(is_hovered, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(palette.tile_hover_bg_rgba))
                        .border_1()
                        .border_color(rgba(palette.tile_hover_border_rgba)),
                )
            })
            .into_any_element()
    }

    fn render_round_icon_button(
        &self,
        id: &'static str,
        icon_path: &'static str,
        tooltip: Option<&'static str>,
        scale: f32,
        palette: MosaicPalette,
        is_play_all: bool,
        play_all_binding: Option<(i64, u64, u64)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = layout::DETAIL_BUTTON_DIAMETER * scale;
        let glyph_size = layout::DETAIL_BUTTON_GLYPH_SIZE * scale;
        let btn_state = if is_play_all {
            self.play_all_btn
        } else {
            self.close_btn
        };
        let bg_rgba = if btn_state.pressed {
            palette.detail_button_pressed_rgba
        } else if btn_state.hovered {
            palette.detail_button_hover_rgba
        } else {
            0x00_00_00_00
        };

        div()
            .id(id)
            .w(px(layout::DETAIL_BUTTON_DIAMETER))
            .h(px(layout::DETAIL_BUTTON_DIAMETER))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when_some(tooltip, |this, tip| this.tooltip(build_tooltip(tip)))
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                let now = this.now_ms();
                let cfg = this.state.config();
                let slot = if is_play_all {
                    &mut this.play_all_btn
                } else {
                    &mut this.close_btn
                };
                if slot.hovered != *hovered {
                    slot.hovered = *hovered;
                    if !*hovered {
                        slot.pressed = false;
                    }
                    slot.retarget(now, cfg);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let now = this.now_ms();
                    let cfg = this.state.config();
                    let slot = if is_play_all {
                        &mut this.play_all_btn
                    } else {
                        &mut this.close_btn
                    };
                    if !slot.pressed {
                        slot.pressed = true;
                        slot.retarget(now, cfg);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let now = this.now_ms();
                    let cfg = this.state.config();
                    let slot = if is_play_all {
                        &mut this.play_all_btn
                    } else {
                        &mut this.close_btn
                    };
                    if slot.pressed {
                        slot.pressed = false;
                        slot.retarget(now, cfg);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let now = this.now_ms();
                    let cfg = this.state.config();
                    let slot = if is_play_all {
                        &mut this.play_all_btn
                    } else {
                        &mut this.close_btn
                    };
                    if slot.pressed {
                        slot.pressed = false;
                        slot.retarget(now, cfg);
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if is_play_all {
                    if let Some((album_id, generation, request_token)) = play_all_binding {
                        let event =
                            this.state
                                .request_play_all_bound(album_id, generation, request_token);
                        this.emit_one(event, cx);
                    }
                } else {
                    let events = this.state.close_album(this.now_ms());
                    this.sync_scroll_reset();
                    this.emit_events(events, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .w(px(d))
                    .h(px(d))
                    .rounded(px(d * 0.5))
                    .bg(rgba(bg_rgba))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(icon_path)
                            .size(px(glyph_size))
                            .text_color(rgb(palette.detail_button_glyph_rgb)),
                    ),
            )
            .into_any_element()
    }

    fn render_song_row(
        &self,
        row_index: usize,
        binding: Option<MosaicTrackBinding>,
        track: &MosaicTrackItem,
        album: &MosaicAlbumItem,
        row_width: f32,
        thumb_px: u32,
        palette: MosaicPalette,
        strings: MosaicStrings,
        show_download: bool,
        entity: &gpui::WeakEntity<Self>,
    ) -> AnyElement {
        let m = layout::compute_song_row_layout(row_width, false);
        let is_selected = self.state.selected_track_id() == Some(track.track_id);
        let is_local = track.is_local();
        let row_bg = if track.is_current || is_selected {
            palette.row_current_bg_rgba
        } else {
            0x00_00_00_00
        };
        let title_text: SharedString = if track.title.is_empty() {
            SharedString::new_static(strings.unknown_track)
        } else {
            SharedString::from(track.title.clone())
        };
        let artist_base = if track.artist.is_empty() {
            strings.unknown_artist
        } else {
            track.artist.as_str()
        };
        let subtitle_text = SharedString::from(layout::format_song_subtitle(
            artist_base,
            &track.album,
            m.compact,
        ));
        let album_text: SharedString = if track.album.is_empty() {
            SharedString::new_static(strings.unknown_album)
        } else {
            SharedString::from(track.album.clone())
        };
        let duration_text = SharedString::from(track.formatted_duration());
        let cover_target = layout::resolve_cover_target(
            album.album_id,
            album.cover_uri.as_deref(),
            album.request_artwork,
        );
        let cover_el = render_cover_layer(
            ElementId::named_usize("mosaic-row-cover", row_index),
            cover_target,
            thumb_px,
            false,
        );
        let slot_name = SharedString::from(format!("mosaic-song-row-{row_index}"));
        let row_hover_bg = palette.row_hover_bg_rgba;
        let action_hover_bg = palette.row_action_hover_rgba;
        let action_pressed_bg = palette.row_action_pressed_rgba;

        let e_click = entity.clone();
        let e_aux = entity.clone();
        let e_play = entity.clone();
        let e_download = entity.clone();
        let e_favorite = entity.clone();
        let e_next = entity.clone();

        let action_btn = |id: ElementId,
                          group_name: SharedString,
                          glyph: &'static str,
                          tip: &'static str,
                          enabled: bool,
                          highlighted: bool,
                          on_trigger: Box<dyn Fn(&mut App) + 'static>| {
            div()
                .id(id)
                .group(group_name.clone())
                .w(px(m.action_slot_width))
                .h(px(layout::SONG_ROW_ACTION_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .opacity(if enabled {
                    1.0
                } else {
                    layout::SONG_ROW_DISABLED_OPACITY
                })
                .tooltip(build_tooltip(tip))
                .when(enabled, |this| {
                    this.cursor_pointer().on_click(move |_, _, cx| {
                        on_trigger(cx);
                        cx.stop_propagation();
                    })
                })
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "{group_name}-pill"
                        ))))
                        .w(px(layout::SONG_ROW_ACTION_PILL_SIZE))
                        .h(px(layout::SONG_ROW_ACTION_PILL_SIZE))
                        .rounded(px(layout::SONG_ROW_ACTION_PILL_RADIUS))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(enabled, |this| {
                            this.group_hover(group_name, move |s| s.bg(rgba(action_hover_bg)))
                                .active(move |s| s.bg(rgba(action_pressed_bg)))
                        })
                        .child(
                            icon(glyph)
                                .size(px(layout::SONG_ROW_ACTION_GLYPH_SIZE))
                                .text_color(rgb(if highlighted {
                                    palette.accent_rgb
                                } else {
                                    palette.row_secondary_text_rgb
                                })),
                        ),
                )
        };

        let download_tip = if is_local {
            strings.local_no_download
        } else {
            strings.download
        };
        let fav_glyph = if track.liked {
            LISTENFREE_HEART_FILLED
        } else {
            LISTENFREE_HEART
        };
        let fav_tip = if track.liked {
            strings.remove_favorite
        } else {
            strings.favorite
        };

        div()
            .id(ElementId::named_usize("mosaic-song-row", row_index))
            .group(slot_name.clone())
            .relative()
            .w_full()
            .h(px(m.height))
            .rounded(px(m.radius))
            .bg(rgba(row_bg))
            .when(!(track.is_current || is_selected), |this| {
                this.hover(move |s| s.bg(rgba(row_hover_bg)))
            })
            .on_click(move |ev: &ClickEvent, _, cx| {
                let double_click = ev.click_count() >= 2;
                let _ = e_click.update(cx, |this, cx| {
                    if let Some(binding) = binding {
                        let selected = this.state.select_track_bound(binding);
                        if double_click {
                            let ev = this.state.activate_track_bound(binding);
                            this.emit_one(ev, cx);
                        }
                        if selected || double_click {
                            cx.notify();
                        }
                    }
                    cx.stop_propagation();
                });
            })
            .on_aux_click(move |ev: &ClickEvent, window, cx| {
                if ev.is_right_click() {
                    let pos = ev.position();
                    let _ = e_aux.update(cx, |this, cx| {
                        if let Some(binding) = binding
                            && this.state.open_context_menu_bound(
                                binding,
                                pos.x.into(),
                                pos.y.into(),
                            )
                        {
                            let _ = this.state.select_track_bound(binding);
                            this.focus_handle.focus(window, cx);
                            cx.notify();
                        }
                        cx.stop_propagation();
                    });
                }
            })
            // Index label (hidden on row hover)
            .child(
                div()
                    .absolute()
                    .left(px(2.0))
                    .top_0()
                    .w(px(m.number_width - 2.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .group_hover(slot_name.clone(), |s| s.opacity(0.0))
                    .text_size(px(12.0))
                    .text_color(rgb(if track.is_current {
                        palette.accent_rgb
                    } else {
                        palette.row_muted_text_rgb
                    }))
                    .when(cfg!(target_os = "windows"), |el| {
                        el.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(format!("{}", row_index + 1)),
            )
            // Hover play button
            .child(
                div()
                    .id(ElementId::named_usize("mosaic-row-play", row_index))
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(m.number_width))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.0)
                    .group_hover(slot_name.clone(), |s| s.opacity(1.0))
                    .cursor_pointer()
                    .tooltip(build_tooltip(strings.play_now))
                    .on_click(move |_, _, cx| {
                        let _ = e_play.update(cx, |this, cx| {
                            if let Some(binding) = binding {
                                let ev = this.state.activate_track_bound(binding);
                                this.emit_one(ev, cx);
                            }
                            cx.stop_propagation();
                        });
                    })
                    .child(
                        icon(LISTENFREE_PLAY)
                            .size(px(layout::SONG_ROW_PLAY_GLYPH_SIZE))
                            .text_color(rgb(palette.row_primary_text_rgb)),
                    ),
            )
            // Shared album thumbnail
            .child(
                div()
                    .absolute()
                    .left(px(m.cover_x))
                    .top(px((m.height - m.cover_size) * 0.5))
                    .w(px(m.cover_size))
                    .h(px(m.cover_size))
                    .rounded(px(layout::SONG_ROW_COVER_RADIUS))
                    .overflow_hidden()
                    .child(render_placeholder(
                        30.0_f32.min(m.cover_size * 0.5),
                        palette.placeholder_bg_rgb,
                        palette.placeholder_glyph_rgba,
                    ))
                    .when_some(cover_el, |this, el| {
                        this.child(div().absolute().inset_0().child(el))
                    }),
            )
            // Title + artist (and ` · album` in compact mode)
            .child(
                div()
                    .absolute()
                    .left(px(m.title_x))
                    .top_0()
                    .w(px(m.title_width))
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(layout::SONG_ROW_TITLE_SPACING))
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(m.title_font_size))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.row_primary_text_rgb))
                            .when(cfg!(target_os = "windows"), |el| {
                                el.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(title_text),
                    )
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(m.subtitle_font_size))
                            .text_color(rgb(palette.row_secondary_text_rgb))
                            .when(cfg!(target_os = "windows"), |el| {
                                el.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(subtitle_text),
                    ),
            )
            // Hover action slot (geometry reserved even when hidden)
            .child(
                div()
                    .absolute()
                    .left(px(m.actions_x))
                    .top(px((m.height - layout::SONG_ROW_ACTION_HEIGHT) * 0.5))
                    .w(px(m.actions_width))
                    .h(px(layout::SONG_ROW_ACTION_HEIGHT))
                    .opacity(0.0)
                    .group_hover(slot_name, |s| s.opacity(1.0))
                    .flex()
                    .items_center()
                    .when(show_download, |this| {
                        this.child(action_btn(
                            ElementId::named_usize("mosaic-row-dl", row_index),
                            SharedString::from(format!("mosaic-row-dl-g-{row_index}")),
                            LISTENFREE_DOWNLOAD,
                            download_tip,
                            !is_local,
                            false,
                            Box::new(move |cx| {
                                let _ = e_download.update(cx, |this, cx| {
                                    if let Some(binding) = binding {
                                        let ev = this.state.trigger_track_command_bound(
                                            MosaicTrackCommand::Download,
                                            binding,
                                        );
                                        this.emit_one(ev, cx);
                                    }
                                });
                            }),
                        ))
                    })
                    .child(action_btn(
                        ElementId::named_usize("mosaic-row-fav", row_index),
                        SharedString::from(format!("mosaic-row-fav-g-{row_index}")),
                        fav_glyph,
                        fav_tip,
                        true,
                        track.liked,
                        Box::new(move |cx| {
                            let _ = e_favorite.update(cx, |this, cx| {
                                if let Some(binding) = binding {
                                    let ev = this.state.trigger_track_command_bound(
                                        MosaicTrackCommand::Favorite,
                                        binding,
                                    );
                                    this.emit_one(ev, cx);
                                }
                            });
                        }),
                    ))
                    .child(action_btn(
                        ElementId::named_usize("mosaic-row-next", row_index),
                        SharedString::from(format!("mosaic-row-next-g-{row_index}")),
                        LISTENFREE_PLAY_NEXT,
                        strings.play_next,
                        true,
                        false,
                        Box::new(move |cx| {
                            let _ = e_next.update(cx, |this, cx| {
                                if let Some(binding) = binding {
                                    let ev = this.state.trigger_track_command_bound(
                                        MosaicTrackCommand::PlayNext,
                                        binding,
                                    );
                                    this.emit_one(ev, cx);
                                }
                            });
                        }),
                    )),
            )
            // Album column (hidden below 620px compact breakpoint)
            .when(!m.compact, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(m.album_x))
                        .top_0()
                        .w(px(m.album_width))
                        .h_full()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(m.album_font_size))
                        .text_color(rgb(palette.row_secondary_text_rgb))
                        .when(cfg!(target_os = "windows"), |el| {
                            el.font_family(layout::FONT_FAMILY_WINDOWS)
                        })
                        .child(album_text),
                )
            })
            // Duration column
            .child(
                div()
                    .absolute()
                    .left(px(m.time_x))
                    .top_0()
                    .w(px(m.time_width))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.row_muted_text_rgb))
                    .when(cfg!(target_os = "windows"), |el| {
                        el.font_family(layout::FONT_FAMILY_WINDOWS)
                    })
                    .child(duration_text),
            )
            .into_any_element()
    }

    fn render_detail_overlay(
        &self,
        tile: &ProjectedTile,
        album: &MosaicAlbumItem,
        palette: MosaicPalette,
        strings: MosaicStrings,
        play_scale: f32,
        close_scale: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let expansion = self.state.expansion();
        let content_opacity = layout::detail_content_opacity(expansion);
        let tracks_w = (tile.screen_rect.width - layout::DETAIL_TRACKS_X * 2.0).max(0.0);
        let tracks_h = (tile.screen_rect.height
            - layout::DETAIL_TRACKS_Y
            - layout::DETAIL_TRACKS_BOTTOM_MARGIN)
            .max(0.0);
        let track_count = self.state.selected_tracks().len();
        let row_height = layout::compute_song_row_layout(tracks_w, false).height;
        let max_scroll = layout::compute_tracks_max_scroll(track_count, row_height, tracks_h);
        let thumb_px = layout::artwork_pixels_for_thumbnail(window.scale_factor());
        let title: SharedString = if album.title.is_empty() {
            SharedString::new_static(strings.unknown_album)
        } else {
            SharedString::from(album.title.clone())
        };
        let subtitle = SharedString::from(layout::format_detail_subtitle(
            &album.artist,
            track_count,
            self.state.config().locale,
        ));

        let entity_list = cx.entity().downgrade();
        let scroll_handle = self.tracks_scroll_handle.clone();
        let wheel_scroll_handle = self.tracks_scroll_handle.clone();
        let show_download = self.state.config().show_download;
        let selected_album_id = album.album_id;
        let selected_generation = self.state.snapshot().generation;
        let selected_request_token = self.state.selection().map(|s| s.request_token).unwrap_or(0);
        let play_all_binding = if self.state.has_valid_tracks() {
            Some((
                selected_album_id,
                selected_generation,
                selected_request_token,
            ))
        } else {
            None
        };

        let play_btn = self.render_round_icon_button(
            "mosaic-play-all",
            LISTENFREE_PLAY,
            Some(strings.play_all),
            play_scale,
            palette,
            true,
            play_all_binding,
            cx,
        );
        let close_btn = self.render_round_icon_button(
            "mosaic-close-detail",
            LISTENFREE_CLOSE,
            None,
            close_scale,
            palette,
            false,
            None,
            cx,
        );

        div()
            .id("mosaic-album-detail")
            .absolute()
            .left(px(tile.screen_rect.x))
            .top(px(tile.screen_rect.y))
            .w(px(tile.screen_rect.width.max(0.0)))
            .h(px(tile.screen_rect.height.max(0.0)))
            .opacity(expansion.clamp(0.0, 1.0) as f32)
            .overflow_hidden()
            .occlude()
            .on_hover(cx.listener(|this, hovered, _, _| {
                this.state.set_details_hovered(*hovered);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_scroll_wheel(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(three_stop_vertical_scrim(
                layout::DETAIL_SCRIM_MID_STOP,
                palette.detail_scrim_top_rgba,
                palette.detail_scrim_mid_rgba,
                palette.detail_scrim_bottom_rgba,
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(content_opacity)
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::DETAIL_TITLE_X))
                            .top(px(layout::DETAIL_TITLE_Y))
                            .w(px((tile.screen_rect.width
                                - layout::DETAIL_TITLE_RIGHT_RESERVE)
                                .max(0.0)))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::DETAIL_TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.detail_title_rgb))
                            .when(cfg!(target_os = "windows"), |el| {
                                el.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(title),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::DETAIL_SUBTITLE_X))
                            .top(px(layout::DETAIL_SUBTITLE_Y))
                            .w(px((tile.screen_rect.width
                                - layout::DETAIL_SUBTITLE_HORIZONTAL_RESERVE)
                                .max(0.0)))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(layout::DETAIL_SUBTITLE_FONT_SIZE))
                            .text_color(rgb(palette.detail_subtitle_rgb))
                            .when(cfg!(target_os = "windows"), |el| {
                                el.font_family(layout::FONT_FAMILY_WINDOWS)
                            })
                            .child(subtitle),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(layout::DETAIL_BUTTONS_RIGHT_MARGIN))
                            .top(px(layout::DETAIL_BUTTONS_Y))
                            .flex()
                            .items_center()
                            .gap(px(layout::DETAIL_BUTTONS_SPACING))
                            .child(play_btn)
                            .child(close_btn),
                    )
                    .child(
                        div()
                            .id("mosaic-album-tracks-wrap")
                            .absolute()
                            .left(px(layout::DETAIL_TRACKS_X))
                            .top(px(layout::DETAIL_TRACKS_Y))
                            .w(px(tracks_w))
                            .h(px(tracks_h))
                            .overflow_hidden()
                            .on_scroll_wheel(cx.listener(
                                move |this, ev: &ScrollWheelEvent, window, cx| {
                                    let raw_dy: f32 = ev.delta.pixel_delta(px(1.0)).y.into();
                                    let delta_y = layout::convert_tracks_wheel_gpui(
                                        ev.delta.precise(),
                                        raw_dy as f64,
                                    ) as f32;
                                    let current_y: f32 = wheel_scroll_handle
                                        .0
                                        .borrow()
                                        .base_handle
                                        .offset()
                                        .y
                                        .into();
                                    let next_y = layout::clamp_tracks_scroll_offset(
                                        current_y, delta_y, max_scroll,
                                    );
                                    wheel_scroll_handle
                                        .0
                                        .borrow()
                                        .base_handle
                                        .set_offset(point(px(0.0), px(next_y)));
                                    this.state.set_tracks_scroll_offset_y(next_y);
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    cx.notify();
                                },
                            ))
                            .child(
                                uniform_list(
                                    "mosaic-album-tracks",
                                    track_count,
                                    move |range, _, cx| {
                                        let Ok(rows) = entity_list.update(cx, |this, _| {
                                            let Some(sel) = this.state.selection() else {
                                                return Vec::new();
                                            };
                                            if sel.album_id != selected_album_id
                                                || this.state.snapshot().generation
                                                    != selected_generation
                                                || sel.request_token != selected_request_token
                                            {
                                                return Vec::new();
                                            }
                                            let Some(live_album) = this.state.selected_album()
                                            else {
                                                return Vec::new();
                                            };
                                            let tracks = this.state.selected_tracks();
                                            let mut items = Vec::with_capacity(range.len());
                                            for idx in range {
                                                if let Some(track) = tracks.get(idx) {
                                                    let binding = this.state.track_binding(idx);
                                                    items.push(this.render_song_row(
                                                        idx,
                                                        binding,
                                                        track,
                                                        live_album,
                                                        tracks_w,
                                                        thumb_px,
                                                        palette,
                                                        strings,
                                                        show_download,
                                                        &entity_list,
                                                    ));
                                                }
                                            }
                                            items
                                        }) else {
                                            return Vec::new();
                                        };
                                        rows
                                    },
                                )
                                .w_full()
                                .h_full()
                                .track_scroll(&scroll_handle),
                            ),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(rgba(palette.detail_border_rgba)),
            )
            .into_any_element()
    }

    fn render_context_menu(
        &self,
        menu: &MosaicContextMenuState,
        viewport_w: f32,
        viewport_h: f32,
        palette: MosaicPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cfg = self.state.config();
        let m = layout::compute_menu_layout(
            menu.cursor_x,
            menu.cursor_y,
            viewport_w,
            viewport_h,
            menu.is_local,
            menu.is_radio,
            cfg.playlist_mode,
            cfg.locale,
        );

        let menu_binding = MosaicTrackBinding {
            album_id: menu.album_id,
            track_id: menu.track_id,
            generation: menu.generation,
            request_token: menu.request_token,
        };
        let mut list = div().w_full().flex().flex_col();

        for (idx, item) in m.items.iter().enumerate() {
            let cmd = item.command;
            let unavailable = !self.destructive_commands_available && matches!(cmd,
                MosaicTrackCommand::RemoveFromLibrary | MosaicTrackCommand::DeleteFromDisk);
            let enabled = item.enabled && !unavailable;
            let label = if unavailable {
                format!("{}{}", item.label, if cfg.locale == MosaicLocale::ZhCn { "（待接入）" } else { " (N/A)" })
            } else { item.label.to_owned() };
            let destructive = item.destructive;
            let hover_rgba = if destructive {
                palette.menu_destructive_hover_bg_rgba
            } else {
                palette.menu_hover_bg_rgba
            };
            let text_rgb = if !enabled {
                palette.menu_muted_text_rgb
            } else if destructive {
                palette.menu_destructive_text_rgb
            } else {
                palette.menu_text_rgb
            };

            let row = div()
                .relative()
                .w_full()
                .h(px(item.row_height))
                .when(item.separator_before, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left(px(layout::MENU_SEPARATOR_INSET))
                            .right(px(layout::MENU_SEPARATOR_INSET))
                            .top(px(layout::MENU_SEPARATOR_TOP_Y))
                            .h(px(layout::MENU_SEPARATOR_HEIGHT))
                            .bg(rgba(palette.menu_divider_rgba)),
                    )
                })
                .child(
                    div()
                        .id(ElementId::named_usize("mosaic-menu-item", idx))
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(if item.separator_before {
                            layout::MENU_SEPARATOR_SPACE
                        } else {
                            0.0
                        }))
                        .h(px(layout::MENU_ITEM_HEIGHT))
                        .rounded(px(layout::MENU_ITEM_RADIUS))
                        .px(px(layout::MENU_ITEM_HORIZONTAL_PADDING))
                        .flex()
                        .items_center()
                        .when(enabled, |this| {
                            this.cursor_pointer()
                                .hover(move |s| s.bg(rgba(hover_rgba)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let ev =
                                        this.state.trigger_menu_command_bound(cmd, menu_binding);
                                    this.emit_one(ev, cx);
                                    cx.stop_propagation();
                                    cx.notify();
                                }))
                        })
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(layout::MENU_ITEM_FONT_SIZE))
                                .text_color(rgb(text_rgb))
                                .when(cfg!(target_os = "windows"), |el| {
                                    el.font_family(layout::FONT_FAMILY_WINDOWS)
                                })
                                .child(label),
                        ),
                );
            list = list.child(row);
        }

        div()
            .id("mosaic-context-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.close_context_menu();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.state.close_context_menu();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_scroll_wheel(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("mosaic-song-context-menu")
                    .absolute()
                    .left(px(m.x))
                    .top(px(m.y))
                    .w(px(m.width))
                    .h(px(m.height))
                    .rounded(px(layout::MENU_RADIUS))
                    .bg(rgba(palette.menu_bg_rgba))
                    .border_1()
                    .border_color(rgba(palette.menu_border_rgba))
                    .shadow_lg()
                    .overflow_hidden()
                    .p(px(layout::MENU_PADDING))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        if this.state.close_context_menu() {
                            cx.notify();
                        }
                    }))
                    .child(list),
            )
            .into_any_element()
    }
}

impl Focusable for ListenFreeAlbumMosaic {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ListenFreeAlbumMosaic {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (viewport_w, viewport_h) = self.viewport_override.unwrap_or_else(|| {
            let vp = window.viewport_size();
            (f32::from(vp.width) as f64, f32::from(vp.height) as f64)
        });
        let resized=self.state.set_viewport(viewport_w, viewport_h);
        self.emit_events(resized,cx);

        let now_ms = self.now_ms();
        let (state_animating, events) = self.state.tick(now_ms);
        self.sync_scroll_reset();
        self.emit_events(events, cx);

        let (play_scale, _) = self.play_all_btn.anim.advance(now_ms);
        let (close_scale, _) = self.close_btn.anim.advance(now_ms);
        if state_animating
            || self.play_all_btn.anim.is_animating()
            || self.close_btn.anim.is_animating()
        {
            window.request_animation_frame();
        }

        let cfg = self.state.config();
        let palette = MosaicPalette::for_theme(cfg.dark_mode);
        let strings = MosaicStrings::for_locale(cfg.locale);
        let albums = self.state.snapshot().albums.clone();
        let uncached_wall = albums.len() > WALL_TILE_SHARED_CACHE_LIMIT;
        let projected = self.state.projected_tiles();

        let mut selected_tile: Option<ProjectedTile> = None;
        let mut tile_elements = Vec::with_capacity(projected.len());
        for tile in &projected {
            let Some(album) = albums.get(tile.album_index) else {
                continue;
            };
            if tile.is_selected {
                selected_tile = Some(tile.clone());
            }
            tile_elements.push(self.render_tile(tile, album, palette, strings, uncached_wall, cx));
        }

        let detail_overlay = selected_tile.and_then(|tile| {
            let album = self.state.selected_album()?;
            Some(self.render_detail_overlay(
                &tile,
                album,
                palette,
                strings,
                play_scale as f32,
                close_scale as f32,
                window,
                cx,
            ))
        });

        let context_menu_overlay = self.state.context_menu().cloned().map(|menu| {
            self.render_context_menu(&menu, viewport_w as f32, viewport_h as f32, palette, cx)
        });

        let empty_visible = albums.is_empty();
        let empty_x = (cfg.sidebar_width as f32) + layout::EMPTY_LEFT_EXTRA;
        let empty_w = ((viewport_w as f32) - empty_x - layout::EMPTY_RIGHT_MARGIN).max(0.0);
        let empty_body = if !self.state.snapshot().filter_text.is_empty() {
            strings.empty_no_match
        } else {
            strings.empty_library
        };

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .relative()
            .w_full()
            .h_full()
            .bg(rgb(palette.wall_bg_rgb))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    this.state.begin_wall_press(x as f64, y as f64);
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    if this.state.drag().has_pointer_down() {
                        this.state.end_wall_press();
                    }
                    return;
                }
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let events = this.state.update_wall_drag(x as f64, y as f64);
                if !events.is_empty() {
                    this.emit_events(events, cx);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.state.end_wall_press() { cx.notify(); }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    let active = this.state.drag().is_active();
                    this.state.cancel_wall_drag();
                    if active { cx.notify(); }
                }),
            )
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                let raw = ev.delta.pixel_delta(px(1.0));
                let dx: f32 = raw.x.into();
                let dy: f32 = raw.y.into();
                let (pan_dx, pan_dy) =
                    layout::convert_wall_wheel_gpui(ev.delta.precise(), dx as f64, dy as f64);
                let events = this.state.apply_wall_wheel_delta(pan_dx, pan_dy);
                if !events.is_empty() {
                    this.emit_events(events, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .children(tile_elements)
            // Top 88px fade gradient (`AlbumMosaicPage.qml:150-157`).
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .h(px(layout::HEADER_FADE_HEIGHT))
                    .child(three_stop_vertical_scrim(
                        layout::HEADER_FADE_MID_STOP,
                        palette.header_fade_top_rgba,
                        palette.header_fade_mid_rgba,
                        palette.header_fade_bottom_rgba,
                    )),
            )
            .when_some(detail_overlay, |this, el| this.child(el))
            .when_some(context_menu_overlay, |this, el| this.child(gpui::deferred(el)))
            .when(empty_visible, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(empty_x))
                        .top(px(layout::EMPTY_TOP_Y))
                        .w(px(empty_w))
                        .flex()
                        .flex_col()
                        .gap(px(layout::EMPTY_SPACING))
                        .child(
                            div()
                                .text_size(px(layout::EMPTY_TITLE_FONT_SIZE))
                                .text_color(rgb(palette.empty_title_rgb))
                                .when(cfg!(target_os = "windows"), |el| {
                                    el.font_family(layout::FONT_FAMILY_WINDOWS)
                                })
                                .child(strings.empty_title),
                        )
                        .child(
                            div()
                                .text_size(px(layout::EMPTY_BODY_FONT_SIZE))
                                .text_color(rgb(palette.empty_body_rgb))
                                .when(cfg!(target_os = "windows"), |el| {
                                    el.font_family(layout::FONT_FAMILY_WINDOWS)
                                })
                                .child(empty_body),
                        ),
                )
            })
    }
}
