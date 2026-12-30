//! Original `AppShell.qml:900-1033` left-sidebar live playback queue (`sidebarQueue`).
//!
//! Displays the active playback queue under the sidebar's `List` section:
//! - Row height `44px`, corner radius `12px`, `6px` vertical spacing (`50px` stride)
//! - `36×36px` cover art (`radius: 8px`), centered with exact `4px` uniform padding
//!   and concentric corners (`8 + 4 = 12`) inside the `44×44` collapsed frame
//! - Title (`12px` SemiBold) + Artist (`10px` secondary) when expanded
//! - Active track highlighted with `nav_button_active` + 1 device-px border
//! - Left-click activates the track; right-click or hover `×` button removes it
//! - Trailing clearance (`100px`) keeps the last track above the floating player island
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, rgb, rgba, uniform_list,
};
use meliora_core::sync::RecoveredRwLock;
use meliora_playback::interface::PlaybackInterface;
use rustc_hash::FxHashMap;

use crate::ui::{
    components::{
        icons::{LISTENFREE_CLOSE, LISTENFREE_MUSIC, icon},
        managed_image::{ManagedImageKey, managed_image},
    },
    library::sidebar::listenfree_navigation::{
        SIDEBAR_CONTENT_MARGIN, SIDEBAR_EXPANDED_WIDTH, SIDEBAR_QUEUE_COVER_LEFT,
        SIDEBAR_QUEUE_COVER_SIZE, compute_sidebar_visuals,
    },
    models::Models,
    queue_metadata,
};

const ROW_HEIGHT: f32 = 44.0;
const ROW_SPACING: f32 = 6.0;
const COVER_SIZE: f32 = SIDEBAR_QUEUE_COVER_SIZE;
const COVER_RADIUS: f32 = 8.0;
const COVER_TEXT_GAP: f32 = 10.0;
/// Three empty 50px slots (`150px`) let songs extend flush to the window bottom
/// behind the floating Liquid Glass island while scrolling to the end lifts the
/// final track cleanly above the expanded island.
const TRAILING_CLEARANCE_ROWS: usize = 3;

pub(super) struct SidebarQueueList {
    scroll: UniformListScrollHandle,
    observed_uids: FxHashMap<u64, Subscription>,
}

impl SidebarQueueList {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let models = cx.global::<Models>();
            let queue = models.queue.clone();
            let animated_width = models.animated_sidebar_width.clone();
            let collapsed = models.sidebar_collapsed.clone();
            let nav = models.switcher_model.clone();
            let settings_open = models.settings_open.clone();
            cx.observe(&queue, |this: &mut Self, _, cx| {
                this.prune_subscriptions(cx);
                cx.notify();
            })
            .detach();
            cx.observe(&animated_width, |_, _, cx| cx.notify()).detach();
            cx.observe(&collapsed, |_, _, cx| cx.notify()).detach();
            cx.observe(&nav, |_, _, cx| cx.notify()).detach();
            cx.observe(&settings_open, |_, _, cx| cx.notify()).detach();
            Self {
                scroll: UniformListScrollHandle::new(),
                observed_uids: FxHashMap::default(),
            }
        })
    }

    fn prune_subscriptions(&mut self, cx: &App) {
        let queue = cx.global::<Models>().queue.read(cx);
        let rows = queue.data.read_recovered();
        if rows.is_empty() {
            self.observed_uids.clear();
            return;
        }
        if self.observed_uids.len() > rows.len().saturating_mul(2).max(64) {
            let live: rustc_hash::FxHashSet<u64> = rows.iter().map(|i| i.uid()).collect();
            self.observed_uids.retain(|uid, _| live.contains(uid));
        }
    }
}

impl Render for SidebarQueueList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mosaic = crate::ui::library::album_view::mosaic_host::mosaic_active(cx);
        let artist_bg = crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        let theme = if mosaic || artist_bg {
            crate::ui::library::album_view::mosaic_host::chrome_theme(cx)
        } else {
            meliora_ui_core::canvas_background::glass_theme(cx).clone()
        };
        let models = cx.global::<Models>();
        let animated_width = f32::from(*models.animated_sidebar_width.read(cx));
        let expanded_width = f32::from(*models.sidebar_width.read(cx)).max(SIDEBAR_EXPANDED_WIDTH);
        let collapsed = *models.sidebar_collapsed.read(cx);
        let visuals = compute_sidebar_visuals(animated_width, collapsed);
        let (count, active_pos) = {
            let queue = models.queue.read(cx);
            (queue.data.read_recovered().len(), queue.position)
        };
        if count == 0 {
            return div().flex_1().min_h(px(0.0)).w_full().into_any_element();
        }

        let total_rows = count + TRAILING_CLEARANCE_ROWS;
        let scale = window.scale_factor().max(1.0);
        let hairline = px(1.0 / scale);
        let label_opacity = visuals.label_opacity;
        let show_remove = !collapsed && animated_width > 140.0;
        let dark_chrome =
            mosaic || artist_bg || meliora_ui_core::canvas_background::is_dark_theme(cx);
        // Fixed expanded text width so the row's right boundary glides smoothly
        // across the text during collapse without shifting the cover or reflowing.
        let text_width = (expanded_width
            - 2.0 * SIDEBAR_CONTENT_MARGIN
            - SIDEBAR_QUEUE_COVER_LEFT
            - COVER_SIZE
            - COVER_TEXT_GAP
            - 32.0)
            .max(48.0);

        let list = uniform_list(
            "sidebar-queue-list",
            total_rows,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let items: Vec<_> = {
                    let queue = cx.global::<Models>().queue.read(cx);
                    let rows = queue.data.read_recovered();
                    range
                        .clone()
                        .map(|idx| rows.get(idx).cloned())
                        .collect()
                };

                range
                    .zip(items)
                    .map(|(idx, maybe_item)| {
                        let Some(item) = maybe_item else {
                            return div()
                                .h(px(ROW_HEIGHT + ROW_SPACING))
                                .w_full()
                                .into_any_element();
                        };

                        let uid = item.uid();
                        let ui_entity = queue_metadata::queue_ui_data(cx, &item);
                        if !this.observed_uids.contains_key(&uid) {
                            let sub = cx.observe(&ui_entity, |_, _, cx| cx.notify());
                            this.observed_uids.insert(uid, sub);
                        }
                        let ui_data = ui_entity.read(cx).clone();
                        let (title, artist, image_key) = match ui_data.as_ref() {
                            Some(data) => {
                                let title = data
                                    .name
                                    .clone()
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or_else(|| fallback_title(&item));
                                let artist = data
                                    .artist_name
                                    .clone()
                                    .unwrap_or_default();
                                let key = ManagedImageKey::queue_cover(data, false)
                                    .unwrap_or_else(|| ManagedImageKey::track_file(item.get_path()));
                                (title, artist, key)
                            }
                            None => (
                                fallback_title(&item),
                                SharedString::default(),
                                ManagedImageKey::track_file(item.get_path()),
                            ),
                        };

                        let is_active = idx == active_pos;
                        let hover_group = SharedString::from(format!("sq-row-{idx}"));

                        let cover = div()
                            .relative()
                            .size(px(COVER_SIZE))
                            .rounded(px(COVER_RADIUS))
                            .overflow_hidden()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .absolute()
                                    .inset(px(1.0))
                                    .rounded(px((COVER_RADIUS - 1.0).max(0.0)))
                                    .bg(rgb(0x8597a5))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        icon(LISTENFREE_MUSIC)
                                            .size(px(16.0))
                                            .text_color(rgba(0xffffffe0)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .child(
                                        managed_image(("sidebar-queue-cover", uid), image_key)
                                            .size(px(COVER_SIZE))
                                            .rounded(px(COVER_RADIUS))
                                            .thumb_max(96)
                                            .object_fit(ObjectFit::Cover),
                                    ),
                            );

                        let row = div()
                            .id(("sidebar-queue-row", idx))
                            .group(hover_group.clone())
                            .relative()
                            .h(px(ROW_HEIGHT))
                            .w_full()
                            .rounded(px(12.0))
                            .pl(px(SIDEBAR_QUEUE_COVER_LEFT))
                            .gap(px(COVER_TEXT_GAP))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .cursor_pointer()
                            .when(is_active, |d| d.bg(theme.nav_button_active))
                            .when(!is_active, |d| {
                                d.hover(|s| s.bg(theme.nav_button_hover))
                            })
                            .on_click(move |_, _, cx| {
                                cx.global::<PlaybackInterface>().jump(idx);
                            })
                            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                                cx.stop_propagation();
                                cx.global::<PlaybackInterface>().remove_item(idx);
                            })
                            .when(is_active, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded(px(12.0))
                                        .border(hairline)
                                        .border_color(theme.nav_button_active_border),
                                )
                            })
                            .child(cover)
                            .child(
                                div()
                                    .w(px(text_width))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .opacity(label_opacity)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(12.0))
                                            .line_height(px(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(title),
                                    )
                                    .when(!artist.is_empty(), |col| {
                                        col.child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .text_size(px(10.0))
                                                .line_height(px(13.0))
                                                .text_color(theme.text_secondary)
                                                .child(artist),
                                        )
                                    }),
                            )
                            .when(show_remove, |d| {
                                d.child(
                                    div()
                                        .id(("sidebar-queue-remove", idx))
                                        .absolute()
                                        .right(px(4.0))
                                        .size(px(26.0))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgba(0x00_00_00_00))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(0.0)
                                        .group_hover(hover_group, |s| s.opacity(1.0))
                                        .hover(move |s| {
                                            meliora_ui_core::glass::droplet_hover(s, dark_chrome)
                                        })
                                        .active(move |s| {
                                            meliora_ui_core::glass::droplet_active(s, dark_chrome)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            cx.global::<PlaybackInterface>().remove_item(idx);
                                        })
                                        .child(
                                            icon(LISTENFREE_CLOSE)
                                                .size(px(13.0))
                                                .text_color(theme.text_secondary),
                                        ),
                                )
                            });

                        div()
                            .h(px(ROW_HEIGHT + ROW_SPACING))
                            .w_full()
                            .pb(px(ROW_SPACING))
                            .child(row)
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_hidden()
            .child(list)
            .into_any_element()
    }
}

fn fallback_title(item: &meliora_playback::queue::QueueItemData) -> SharedString {
    if let Some((Some(name), _, _, _)) = item.persisted_display() {
        if !name.trim().is_empty() {
            return SharedString::from(name);
        }
    }
    item.get_path()
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| SharedString::from(s.to_owned()))
        .unwrap_or_else(|| SharedString::from("Unknown Track"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::library::sidebar::listenfree_navigation::{
        SIDEBAR_COLLAPSED_INNER_WIDTH, SIDEBAR_ITEM_HEIGHT, SIDEBAR_ITEM_RADIUS,
    };

    #[test]
    fn collapsed_queue_cover_frame_is_44x44_square_with_concentric_corners() {
        assert_eq!(ROW_HEIGHT, 44.0);
        assert_eq!(ROW_HEIGHT, SIDEBAR_COLLAPSED_INNER_WIDTH);
        assert_eq!(ROW_HEIGHT, SIDEBAR_ITEM_HEIGHT);
        assert_eq!(COVER_SIZE, 36.0);
        assert_eq!(COVER_RADIUS, 8.0);
        assert_eq!(SIDEBAR_QUEUE_COVER_LEFT, 4.0);
        assert_eq!((ROW_HEIGHT - COVER_SIZE) / 2.0, SIDEBAR_QUEUE_COVER_LEFT);
        assert_eq!(COVER_RADIUS + SIDEBAR_QUEUE_COVER_LEFT, SIDEBAR_ITEM_RADIUS);
    }
}
