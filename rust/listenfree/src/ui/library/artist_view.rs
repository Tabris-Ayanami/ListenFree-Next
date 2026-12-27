use std::{sync::Arc, time::Instant};

use gpui::{prelude::FluentBuilder, *};
use cntp_i18n::{tr, trn};
use crate::ui::{
    app::Pool,
    components::{
        icons::{LISTENFREE_MUSIC, icon},
        managed_image::{ManagedImageKey, managed_image},
        uniform_grid::uniform_grid,
    },
    models::Models,
    theme::Theme,
    util::reduced_motion_enabled,
};
use super::{NavigationHistory, ViewSwitchMessage};
#[allow(dead_code)]
pub(crate) mod listenfree_grid_geometry;
use listenfree_grid_geometry as layout;

// Real library query: no per-frame or per-tile SQL I/O, no image blobs fetched
// until a visible tile asks the existing bounded managed-image decoder.
#[derive(Clone, sqlx::FromRow)]
struct ArtistGridRow {
    id: i64,
    name: Option<String>,
    album_count: i64,
    track_count: i64,
    cover_album_id: Option<i64>,
    cover_track_id: Option<i64>,
}

pub struct ArtistView {
    rows: Arc<Vec<ArtistGridRow>>,
    all_rows: Arc<Vec<ArtistGridRow>>,
    filter_index: Arc<meliora_ui_core::route_filter::RouteFilterIndex>,
    filter_query:String,
    applied_filter:String,
    filter_generation:u64,
    filter_scrolls:std::collections::HashMap<String,f32>,
    pending_filter_scroll:Option<f32>,
    navigation: Entity<NavigationHistory>,
    scroll: UniformListScrollHandle,
    restore: Option<f32>,
    generation: u64,
    load_failed: bool,
}

impl ArtistView {
    pub(super) fn new(cx: &mut App, navigation: Entity<NavigationHistory>, initial_scroll_offset: Option<f32>) -> Entity<Self> {
        cx.new(|cx| {
            let initial_filter=navigation.read(cx).route_filter(ViewSwitchMessage::Artists).to_owned();
            cx.observe(&navigation,|this:&mut Self,nav,cx|{
                let query=nav.read(cx).route_filter(ViewSwitchMessage::Artists).to_owned();
                this.set_filter(query,cx);
            }).detach();
            let mut this = Self {
                rows: Arc::new(Vec::new()),all_rows:Arc::new(Vec::new()),
                filter_index:Arc::new(Default::default()),filter_query:initial_filter,applied_filter:String::new(),
                filter_generation:0,filter_scrolls:Default::default(),pending_filter_scroll:None,
                navigation,
                scroll: UniformListScrollHandle::new(),
                restore: initial_scroll_offset,
                generation: 0,
                load_failed: false,
            };
            this.reload(cx);
            let scanning = cx.global::<Models>().scan_state.clone();
            cx.observe(&scanning, |this: &mut Self, event, cx| {
                if event.read(cx).is_complete_with_changes() {
                    this.reload(cx);
                }
            }).detach();
            this
        })
    }

    fn set_filter(&mut self,query:String,cx:&mut Context<Self>){
        if self.filter_query==query{return;}
        let remember=cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.remember_scroll_position;
        if remember {
            if self.filter_scrolls.len()>=64{self.filter_scrolls.clear();}
            self.filter_scrolls.insert(self.filter_query.clone(),self.get_scroll_offset(cx));
        }else{self.filter_scrolls.clear();}
        self.pending_filter_scroll=Some(if remember{self.filter_scrolls.get(&query).copied().unwrap_or(0.)}else{0.});
        self.filter_query=query;
        self.apply_filter(cx);
    }

    fn apply_filter(&mut self,cx:&mut Context<Self>){
        self.filter_generation=self.filter_generation.wrapping_add(1);
        let generation=self.filter_generation;
        let query=self.filter_query.clone();
        let all=self.all_rows.clone();
        if query.is_empty() {
            self.rows=all;
            self.applied_filter.clear();
            self.restore_filter_scroll();
            cx.notify();
            return;
        }
        let index=self.filter_index.clone();
        cx.spawn(async move|this,cx|{
            let request=query.clone();
            let result=meliora_core::RUNTIME.spawn_blocking(move||index.select(&all,|row|Some(row.id),&request)).await;
            let _=this.update(cx,|this,cx|{
                if this.filter_generation!=generation{return;}
                if let Ok((rows,suggestions))=result{
                    this.rows=Arc::new(rows);
                    this.applied_filter=query.clone();
                    this.restore_filter_scroll();
                    this.navigation.update(cx,|nav,cx|{
                        if nav.set_route_suggestions(ViewSwitchMessage::Artists,&query,suggestions){cx.notify();}
                    });
                    cx.notify();
                }
            });
        }).detach();
    }
    fn restore_filter_scroll(&mut self){
        let restored=self.restore.take();
        if let Some(y)=self.pending_filter_scroll.take().or(restored){
            self.scroll.0.borrow().base_handle.set_offset(point(px(0.),px(-y.max(0.))));
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let pool = cx.global::<Pool>().0.clone();
        cx.spawn(async move |this, cx| {
            let loaded = meliora_core::RUNTIME.spawn(async move {
                sqlx::query_as::<_, ArtistGridRow>(include_str!("../../../queries/library/find_artist_grid.sql"))
                    .fetch_all(&pool).await.map(|rows|{
                        use meliora_ui_core::route_filter::{FilterText,RouteFilterIndex};
                        let index=RouteFilterIndex::new(rows.iter().map(|row|(row.id,FilterText::new(row.name.clone().unwrap_or_default(),[]))));
                        (rows,index)
                    })
            }).await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match loaded {
                    Ok(Ok((rows,index))) => {
                        this.all_rows=Arc::new(rows);
                        this.filter_index=Arc::new(index);
                        this.load_failed=false;
                        this.apply_filter(cx);
                    }
                    _ => this.load_failed = true,
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn get_scroll_offset(&self, _cx: &App) -> f32 {
        self.restore.or(self.pending_filter_scroll).unwrap_or_else(||
            (-self.scroll.0.borrow().base_handle.offset().y).into())
    }
}

struct TileMotion {
    pointer: layout::TileInteractionState,
    scale: f32,
    target: f32,
    transition: Option<(Instant, f32)>,
}
impl Default for TileMotion {
    fn default() -> Self {
        Self { pointer: layout::TileInteractionState::default(), scale: 1.0, target: 1.0, transition: None }
    }
}
impl TileMotion {
    fn retarget(&mut self, reduced: bool) {
        let target = layout::target_tile_scale(self.pointer);
        if target == self.target { return; }
        self.target = target;
        if reduced {
            self.scale = target;
            self.transition = None;
        } else {
            self.transition = Some((Instant::now(), self.scale));
        }
    }
}
pub(super) fn album_count_label(count: i64) -> SharedString {
    trn!("ARTIST_GRID_ALBUMS", "{{count}} album", "{{count}} albums", count = count).into()
}

fn artist_tile(row: &ArtistGridRow, navigation: &Entity<NavigationHistory>, theme: &Theme, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = row.id;
    let navigation = navigation.clone();
    let name: SharedString = row.name.as_deref().filter(|name| !name.is_empty())
        .map(SharedString::from).unwrap_or_else(|| tr!("ARTIST_GRID_UNKNOWN", "Unknown Artist").into());
    let tracks = trn!("ARTIST_GRID_TRACKS", "{{count}} track", "{{count}} tracks", count = row.track_count);
    let albums = album_count_label(row.album_count);
    let subtitle = format!("{tracks} · {albums}");
    let key = row.cover_album_id.map(ManagedImageKey::Album)
        .or_else(|| row.cover_track_id.map(ManagedImageKey::Track));
    let motion = window.use_keyed_state(("artist-motion", id as u64), cx, |_, _| TileMotion::default());
    let reduced = reduced_motion_enabled(cx);
    motion.update(cx, |state, _| {
        if reduced { state.scale = state.target; state.transition = None; }
        if let Some((start, from)) = state.transition {
            let (scale, done) = layout::interpolate_tile_scale(from, state.target,
                start.elapsed().as_secs_f32()*1000.0, layout::INTERACTION_DURATION_MS);
            state.scale = scale;
            if done { state.transition = None; } else { window.request_animation_frame(); }
        }
    });
    let scale = motion.read(cx).scale;
    let side = layout::TILE_SIZE * scale;
    let radius = layout::TILE_CORNER_RADIUS * scale;
    let image = div()
        .size(px(side))
        .rounded(px(radius))
        .bg(rgb(0x8597a5))
        .overflow_hidden()
        .relative().flex().items_center().justify_center()
        .child(icon(LISTENFREE_MUSIC).size(px(layout::PLACEHOLDER_GLYPH_MAX_SIZE*scale)).text_color(rgba(0xffffffe0)))
        .when_some(key, |this, key| {
            this.child(div().absolute().top_0().left_0().size(px(side))
                .child(managed_image(("artist-art", id as u64), key)
                    .size(px(side))
                    .rounded(px(radius))
                    .thumb_max(layout::artwork_pixels_for_tile(layout::TILE_SIZE, window.scale_factor()))
                    .object_fit(ObjectFit::Cover)))
        });
    let hover = motion.clone();
    let down = motion.clone();
    let up = motion.clone();
    let up_out = motion;
    // The fixed hitbox prevents oscillation at the tile edge during the
    // 150ms OutCubic animation. The visual scales about its center.
    div().w_full().h_full().flex().justify_center().child(
        div().id(("artist-tile", id as u64))
            .relative().w(px(layout::TILE_SIZE)).h(px(layout::TILE_HEIGHT))
            .cursor_pointer()
            .on_hover(move |yes, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                hover.update(cx, |state, cx| {
                    if state.pointer.hovered != *yes {
                        state.pointer.hovered = *yes;
                        if !*yes { state.pointer.pressed = false; }
                        state.retarget(reduced); cx.notify();
                    }
                });
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                down.update(cx, |state, cx| {
                    state.pointer.pressed = true; state.retarget(reduced); cx.notify();
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                up.update(cx, |state, cx| {
                    if state.pointer.pressed { state.pointer.pressed = false; state.retarget(reduced); cx.notify(); }
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                let reduced = reduced_motion_enabled(cx);
                up_out.update(cx, |state, cx| {
                    if state.pointer.pressed { state.pointer.pressed = false; state.retarget(reduced); cx.notify(); }
                });
            })
            .on_click(move |_, _, cx| {
                let navigation = navigation.clone();
                cx.defer(move |cx| navigation.update(cx, |_, cx| cx.emit(ViewSwitchMessage::Artist(id))));
            })
            .child(div().absolute().left(px((layout::TILE_SIZE-side)/2.0))
                .top(px(layout::TILE_HEIGHT*(1.0-scale)/2.0)).w(px(side)).h(px(layout::TILE_HEIGHT*scale))
                .child(image)
                .child(div().absolute().top(px(layout::TILE_TITLE_Y*scale)).w_full()
                    .text_size(px(layout::TILE_TITLE_FONT_SIZE*scale)).font_weight(FontWeight::MEDIUM)
                    .text_center().text_color(theme.text).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))
                .child(div().absolute().top(px(layout::TILE_SUBTITLE_Y*scale)).w_full()
                    .text_size(px(layout::TILE_SUBTITLE_FONT_SIZE*scale)).text_center()
                    .text_color(theme.text_secondary).overflow_hidden().whitespace_nowrap().text_ellipsis().child(subtitle)))
    ).into_any_element()
}

impl Render for ArtistView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = meliora_ui_core::canvas_background::theme(cx).clone();
        let rows = self.rows.clone();
        let count = rows.len();
        let nav = self.navigation.clone();
        let tile_theme = theme.clone();
        let scroll = self.scroll.clone();
        div().relative().flex().flex_col().w_full().h_full().min_h(px(0.0))
            .child(div().relative().w_full().h(px(layout::GRID_Y)).flex_shrink_0()
                .child(div().absolute().left(px(layout::HEADER_TITLE_X)).top(px(layout::HEADER_TITLE_Y))
                    .text_size(px(layout::HEADER_TITLE_FONT_SIZE)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text).child(tr!("TABLE_ARTISTS")))
                .child(div().absolute().left(px(layout::HEADER_TITLE_X)).top(px(layout::header_subtitle_y(32.0)))
                    .text_size(px(layout::HEADER_SUBTITLE_FONT_SIZE)).text_color(theme.text_secondary)
                    .child(trn!("ARTIST_GRID_COUNT", "{{count}} artist", "{{count}} artists", count = count))))
            .when(self.load_failed, |this| this.child(div().px(px(layout::GRID_X)).text_color(theme.text_secondary)
                .child(tr!("ARTIST_GRID_READ_FAILED", "Could not load artists"))))
            .child(div().flex_1().min_h(px(0.0)).w_full().px(px(layout::GRID_X)).child(
                uniform_grid("listenfree-artists-grid", count, Some(scroll),
                    move |idx, window, cx| artist_tile(&rows[idx], &nav, &tile_theme, window, cx))
                    .min_item_width(px(layout::CELL_MIN_WIDTH))
                    .fixed_item_height(px(layout::CELL_HEIGHT))
                    .bottom_padding(px(layout::GRID_BOTTOM_MARGIN))
            ))
            .when(!self.applied_filter.is_empty() && self.applied_filter==self.filter_query && count==0 && !self.load_failed,|el|el.child(div().absolute().inset_0().flex().items_center().justify_center().text_size(px(16.)).text_color(theme.text_secondary).child(format!("{}“{}”",if cx.global::<meliora_settings::SettingsGlobal>().model.read(cx).interface.language.starts_with("zh"){"没有找到"}else{"No results for "},self.filter_query))))
    }
}

#[cfg(test)]
mod tests {
    use super::ArtistGridRow;
    use meliora_library::testing::{create_test_pool, seed_library};

    #[::core::prelude::v1::test]
    fn artist_grid_counts_unique_media_and_keeps_co_performer() {
        meliora_core::RUNTIME.block_on(async {
            let (_dir, pool) = create_test_pool("artist-grid-counts").await;
            seed_library(&pool, 2, 2, 2).await;
            sqlx::query("INSERT INTO track_artist(track_id,artist_id) VALUES(0,1)")
                .execute(&pool).await.unwrap();
            let rows = sqlx::query_as::<_, ArtistGridRow>(include_str!("../../../queries/library/find_artist_grid.sql"))
                .fetch_all(&pool).await.unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!((rows[0].id, rows[0].track_count, rows[0].album_count), (0, 2, 1));
            assert_eq!((rows[1].id, rows[1].track_count, rows[1].album_count), (1, 3, 1));
            assert!(rows.iter().all(|row| row.cover_album_id.is_none() && row.cover_track_id.is_none()));
        });
    }
}
