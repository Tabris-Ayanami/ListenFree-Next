//! ListenFree-style `ArtworkTile` GPUI component for album grid mode (`albumGridLayout == true`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/LibraryPage.qml` (lines 14-15, 170-188, 451-489)
//! - `music_player_desktop/components/ArtworkTile.qml`
//! - `music_player_desktop/components/CoverArt.qml` (lines 60, 65, 69-75)
//! - `music_player_desktop/components/AppTheme.qml` (lines 31-34, 80-86)
//! - `music_player_desktop/AppShell.qml` (`albumGridLayout`, `collectionMorph`, lines 130-145, 579-625)
//! - `src/qmlbridge/portable_session.cpp` (lines 91-94)
//!
//! Scope & integration boundaries:
//! - Covers only the grid-mode album card (`albumGridLayout == true`, `portrait: false`).
//!   Default Cover Flow, Mosaic layout, `appearance.albumLayout` persistence, and the
//!   shared `collectionMorph` transition overlay belong to separate integration modules.
//! - Reuses geometry, artwork-tier sizing, and interaction-easing helpers directly from
//!   [`crate::ui::library::artist_view::listenfree_grid_geometry`] rather than duplicating them.
//! - Does not query SQLite or fabricate mock rows; callers supply real library row fields,
//!   navigation callback, optional lazy right-click menu builder, and optional middle-click handler.
//! - The formal AlbumView opt-in supplies stable rows through the existing TableShell cache;
//!   list mode, sorting, persisted view mode, and other tables retain their existing paths.

use std::{rc::Rc, time::Instant};

use cntp_i18n::tr;
use gpui::{prelude::FluentBuilder, *};

use crate::ui::{
    components::{
        context::ContextMenuBuilder,
        icons::{LISTENFREE_MUSIC, icon},
        managed_image::{ManagedImageKey, managed_image},
        table::table_data::{TableDragData, with_drag_handlers, wrap_with_context_menu},
    },
    library::{
        NavigationHistory, ViewSwitchMessage, artist_view::listenfree_grid_geometry as layout,
    },
    theme::Theme,
    util::reduced_motion_enabled,
};

/// Primary click callback receiving the stable SQLite `album.id`.
pub(crate) type AlbumActivateHandler = Rc<dyn Fn(&mut App, i64) + 'static>;

/// Auxiliary click callback (e.g. middle-click `play_album_next`) receiving `album.id`.
pub(crate) type AlbumAuxActionHandler = Rc<dyn Fn(&mut Window, &mut App, i64) + 'static>;

/// Real album row fields consumed by [`listenfree_album_tile`].
#[derive(Clone, Debug)]
pub(crate) struct AlbumTileItem {
    /// Stable SQLite `album.id` used for element keys, motion state,
    /// `ManagedImageKey::Album(album_id)`, and `ViewSwitchMessage::Release`.
    pub(crate) album_id: i64,
    /// Real album title; `None` or empty falls back to `tr!("UNKNOWN_ALBUM")`,
    /// matching `portable_session.cpp:92`.
    pub(crate) title: Option<SharedString>,
    /// Real album artist display string (e.g. `album.artist_display_override`);
    /// `None` or empty renders an empty subtitle, matching `portable_session.cpp:93-94`.
    pub(crate) artist: Option<SharedString>,
    /// Whether to request `ManagedImageKey::Album(album_id)` from `ManagedImage`.
    /// When `false`, skips issuing a cover lookup and leaves the `#8597a5` + music
    /// glyph placeholder visible. When `true` and no cover exists in storage,
    /// `ManagedImage` draws nothing and reveals the same placeholder.
    pub(crate) request_artwork: bool,
}

/// Optional interaction handlers preserving existing album navigation, play, and menu features.
#[derive(Clone, Default)]
pub(crate) struct AlbumTileActions {
    /// Left-click handler invoked via `cx.defer` to avoid re-entrant view switches.
    pub(crate) on_activate: Option<AlbumActivateHandler>,
    /// Optional middle-click handler (e.g. `context_menus::play_album_next`,
    /// matching `Album::handle_middle_mouse` in `library_table.rs`).
    pub(crate) on_middle_click: Option<AlbumAuxActionHandler>,
    /// Optional lazy right-click menu builder (e.g. `album_menu_for_table_shared`),
    /// mounted through the shared `wrap_with_context_menu` scaffold so menus only
    /// build while open.
    pub(crate) context_menu: Option<ContextMenuBuilder>,
    /// Preserve the shared album drag action on the fixed tile hitbox.
    pub(crate) drag_data: Option<TableDragData>,
    /// Preserve previous unavailable-row affordance without removing its menu.
    pub(crate) unavailable: bool,
}

impl AlbumTileActions {
    /// Builds default navigation actions emitting `ViewSwitchMessage::Release(album_id, None)`.
    pub(crate) fn for_navigation(navigation: &Entity<NavigationHistory>) -> Self {
        Self {
            on_activate: Some(navigate_to_album_handler(navigation)),
            ..Self::default()
        }
    }
}

/// Creates a click handler that emits `ViewSwitchMessage::Release(album_id, None)`.
pub(crate) fn navigate_to_album_handler(
    navigation: &Entity<NavigationHistory>,
) -> AlbumActivateHandler {
    let navigation = navigation.clone();
    Rc::new(move |cx: &mut App, album_id: i64| {
        let navigation = navigation.clone();
        navigation.update(cx, |_, cx| {
            cx.emit(ViewSwitchMessage::Release(album_id, None));
        });
    })
}

fn non_empty_text(value: Option<SharedString>) -> Option<SharedString> {
    value.filter(|text| !text.is_empty())
}

// Mirrors ArtistView's per-tile motion state so hover/press scaling uses the exact
// same 1.025 / 0.96 / 150ms OutCubic semantics and stops requesting frames when idle.
struct TileMotion {
    pointer: layout::TileInteractionState,
    scale: f32,
    target: f32,
    transition: Option<(Instant, f32)>,
}

impl Default for TileMotion {
    fn default() -> Self {
        Self {
            pointer: layout::TileInteractionState::default(),
            scale: layout::SCALE_REST,
            target: layout::SCALE_REST,
            transition: None,
        }
    }
}

impl TileMotion {
    fn retarget(&mut self, reduced: bool) {
        let target = layout::target_tile_scale(self.pointer);
        if target == self.target {
            return;
        }
        self.target = target;
        if reduced {
            self.scale = target;
            self.transition = None;
        } else {
            self.transition = Some((Instant::now(), self.scale));
        }
    }

    fn advance(&mut self, elapsed_ms: f32, reduced: bool) -> bool {
        if reduced {
            self.scale = self.target;
            self.transition = None;
            return false;
        }
        let Some((_, from)) = self.transition else {
            return false;
        };
        let (scale, done) = layout::interpolate_tile_scale(
            from,
            self.target,
            elapsed_ms,
            layout::INTERACTION_DURATION_MS,
        );
        self.scale = scale;
        if done {
            self.transition = None;
            false
        } else {
            true
        }
    }
}

/// Renders one ListenFree `ArtworkTile` album card suitable for `UniformGrid` cells
/// configured with `.min_item_width(px(CELL_MIN_WIDTH))` and `.fixed_item_height(px(CELL_HEIGHT))`.
///
/// Matches `ArtworkTile.qml` geometry: 132×132 rounded square cover (radius 13.2, no drop shadow
/// per `CoverArt.qml:62-63`), centered 13px Medium title at `y = 139`, centered 10px artist
/// subtitle at `y = 158`, right-side ellipsis truncation, and fixed 132×175 hitbox with center
/// scaling (`hover: 1.025`, `pressed: 0.96`, `150ms OutCubic`, honoring `reduced_motion`).
///
/// Artwork decode hints derive from unscaled `TILE_SIZE` so hover/press animations never alter
/// the `ManagedImage` cache key or trigger re-decoding.
pub(crate) fn listenfree_album_tile(
    item: AlbumTileItem,
    actions: AlbumTileActions,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let album_id = item.album_id;
    let tile_key = album_id as u64;
    let title: SharedString =
        non_empty_text(item.title).unwrap_or_else(|| tr!("UNKNOWN_ALBUM").into());
    let subtitle: SharedString = non_empty_text(item.artist).unwrap_or_default();
    let title_color = theme.text;
    let subtitle_color = theme.text_secondary;
    let has_activate = actions.on_activate.is_some();

    let motion =
        window.use_keyed_state(("album-motion", tile_key), cx, |_, _| TileMotion::default());
    let reduced = reduced_motion_enabled(cx);
    let mut animating = false;
    motion.update(cx, |state, _| {
        let elapsed_ms = state
            .transition
            .map(|(start, _)| start.elapsed().as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        animating = state.advance(elapsed_ms, reduced);
    });
    if animating {
        window.request_animation_frame();
    }

    let scale = motion.read(cx).scale;
    let side = layout::TILE_SIZE * scale;
    let radius = layout::TILE_CORNER_RADIUS * scale;
    let glyph_size = layout::placeholder_glyph_size(layout::TILE_SIZE) * scale;
    let thumb_pixels = layout::artwork_pixels_for_tile(layout::TILE_SIZE, window.scale_factor());

    let cover_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let cover_probe = cover_bounds.clone();
    // Bare rounded backing (#8597a5) + music glyph (#e0ffffff) matching CoverArt.qml:74-75.
    let image = div()
        .size(px(side))
        .rounded(px(radius))
        .bg(rgb(0x8597a5))
        .overflow_hidden()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon(LISTENFREE_MUSIC)
                .size(px(glyph_size))
                .text_color(rgba(0xffffffe0)),
        )
        .when(item.request_artwork, |this| {
            this.child(
                div().absolute().top_0().left_0().size(px(side)).child(
                    managed_image(("album-art", tile_key), ManagedImageKey::Album(album_id))
                        .size(px(side))
                        .rounded(px(radius))
                        .thumb_max(thumb_pixels)
                        .object_fit(ObjectFit::Cover),
                ),
            )
        })
        .child(
            gpui::canvas(|_, _, _| (), move |bounds, _, _, _| {
                cover_probe.set(Some(bounds));
            })
            .absolute()
            .inset_0(),
        );

    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;

    // Keep the hitbox fixed at 132x175 while scaling only the visual subtree about its
    // center so hover/press animations never oscillate at tile boundaries.
    let tile = div()
        .id(("album-tile", tile_key))
        .relative()
        .w(px(layout::TILE_SIZE))
        .h(px(layout::TILE_HEIGHT))
        .when(has_activate, |this| this.cursor_pointer())
        .when(actions.unavailable, |this| this.opacity(0.5))
        .on_hover(move |yes, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            hover.update(cx, |state, cx| {
                if state.pointer.hovered != *yes {
                    state.pointer.hovered = *yes;
                    if !*yes {
                        state.pointer.pressed = false;
                    }
                    state.retarget(reduced);
                    cx.notify();
                }
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            down.update(cx, |state, cx| {
                if !state.pointer.pressed {
                    state.pointer.pressed = true;
                    state.retarget(reduced);
                    cx.notify();
                }
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            up.update(cx, |state, cx| {
                if state.pointer.pressed {
                    state.pointer.pressed = false;
                    state.retarget(reduced);
                    cx.notify();
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            let reduced = reduced_motion_enabled(cx);
            up_out.update(cx, |state, cx| {
                if state.pointer.pressed {
                    state.pointer.pressed = false;
                    state.retarget(reduced);
                    cx.notify();
                }
            });
        })
        .when_some(actions.on_activate, |this, on_activate| {
            this.on_click(move |_, _, cx| {
                let on_activate = on_activate.clone();
                crate::ui::library::collection_morph::arm_grid_cover_morph(
                    cover_bounds.get(),
                    radius,
                    Some(ManagedImageKey::Album(album_id)),
                    cx,
                );
                cx.defer(move |cx| on_activate(cx, album_id));
            })
        })
        .when_some(actions.on_middle_click, |this, on_middle_click| {
            this.on_aux_click(move |ev, window, cx| {
                if ev.is_middle_click() {
                    on_middle_click(window, cx, album_id);
                }
            })
        })
        .child(
            div()
                .absolute()
                .left(px((layout::TILE_SIZE - side) / 2.0))
                .top(px(layout::TILE_HEIGHT * (1.0 - scale) / 2.0))
                .w(px(side))
                .h(px(layout::TILE_HEIGHT * scale))
                .child(image)
                .child(
                    div()
                        .absolute()
                        .top(px(layout::TILE_TITLE_Y * scale))
                        .w_full()
                        .text_size(px(layout::TILE_TITLE_FONT_SIZE * scale))
                        .font_weight(FontWeight::MEDIUM)
                        .text_center()
                        .text_color(title_color)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(layout::TILE_SUBTITLE_Y * scale))
                        .w_full()
                        .text_size(px(layout::TILE_SUBTITLE_FONT_SIZE * scale))
                        .text_center()
                        .text_color(subtitle_color)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(subtitle),
                ),
        );

    // Scope the context-menu hitbox to the tile itself (fill_container = false),
    // matching ArtworkTile.qml:43 rather than empty cell side margins.
    let tile = with_drag_handlers(tile, actions.drag_data);
    let tile = wrap_with_context_menu(
        ("album-tile-context", tile_key),
        tile,
        actions.context_menu,
        false,
    );

    div()
        .w_full()
        .h_full()
        .flex()
        .justify_center()
        .child(tile)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{TileMotion, non_empty_text};
    use crate::ui::library::artist_view::listenfree_grid_geometry as layout;

    #[test]
    fn non_empty_text_preserves_real_strings_and_drops_empty() {
        assert_eq!(non_empty_text(None), None);
        assert_eq!(non_empty_text(Some("".into())), None);
        assert_eq!(
            non_empty_text(Some("范特西 Fantasy".into())).as_deref(),
            Some("范特西 Fantasy")
        );
        assert_eq!(
            non_empty_text(Some("  Keep Spaces  ".into())).as_deref(),
            Some("  Keep Spaces  ")
        );
    }

    #[test]
    fn tile_motion_tracks_hover_press_and_reduced_motion() {
        let mut motion = TileMotion::default();
        assert_eq!(motion.scale, layout::SCALE_REST);
        assert!(!motion.advance(0.0, false));

        // Hover starts a 150ms OutCubic transition toward 1.025.
        motion.pointer.hovered = true;
        motion.retarget(false);
        assert_eq!(motion.target, layout::SCALE_HOVER);
        assert!(motion.transition.is_some());
        let start = motion.transition.unwrap().0;

        // Retargeting to the same target keeps the in-flight transition intact.
        motion.retarget(false);
        assert_eq!(motion.transition.unwrap().0, start);

        // Pressed takes precedence over hovered (target 0.96).
        motion.pointer.pressed = true;
        motion.retarget(false);
        assert_eq!(motion.target, layout::SCALE_PRESSED);
        assert!(motion.advance(75.0, false));
        assert!((motion.scale - 0.965).abs() <= 0.001);
        assert!(!motion.advance(150.0, false));
        assert_eq!(motion.scale, layout::SCALE_PRESSED);
        assert!(motion.transition.is_none());

        // Reduced motion snaps immediately and stops requesting frames.
        motion.pointer.pressed = false;
        motion.retarget(false);
        assert!(motion.transition.is_some());
        assert!(!motion.advance(10.0, true));
        assert_eq!(motion.scale, layout::SCALE_HOVER);
        assert!(motion.transition.is_none());
    }
}
