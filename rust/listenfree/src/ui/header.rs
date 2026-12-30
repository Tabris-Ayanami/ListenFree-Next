#[cfg(target_os = "macos")]
use super::library::sidebar::listenfree_navigation::MACOS_TRAFFIC_LIGHT_SPACER;
#[cfg(not(target_os = "macos"))]
use super::library::sidebar::listenfree_navigation::{
    TRAFFIC_BUTTON_GAP, TRAFFIC_DOT_SIZE, TRAFFIC_HIT_WIDTH,
};
use super::{
    library::{
        NavigationHistory, ViewSwitchMessage,
        sidebar::{
            collapse_sidebar_label, expand_sidebar_label,
            listenfree_navigation::{
                HEADER_RIGHT_GAP, SIDEBAR_BRAND_ICON_LEFT, SIDEBAR_BRAND_ICON_SIZE,
                SIDEBAR_BRAND_LABEL_GAP, SIDEBAR_CONTENT_MARGIN, SIDEBAR_ITEM_HEIGHT,
                SIDEBAR_ITEM_RADIUS, TOOLBAR_CONTROL_HEIGHT, TOOLBAR_HEIGHT,
                compute_header_search_metrics, compute_sidebar_visuals,
            },
        },
    },
    models::{Models, PlaybackInfo},
    theme::{LIGHT_THEME_ID, Theme},
};
#[cfg(not(target_os = "macos"))]
use crate::ui::components::icons::{CROSS, LISTENFREE_SIDEBAR, MAXIMIZE, MINIMIZE, MINUS};
use crate::ui::design::{ICON_MD, ICON_SM};
use crate::ui::{
    components::input::{TextInput, EnrichedInputAction},
    components::{
        icons::{
            FOLDER_SEARCH, LISTENFREE_CHEVRON_LEFT, LISTENFREE_DOWNLOAD, LISTENFREE_MOON,
            LISTENFREE_SETTINGS, LISTENFREE_SUN, SEARCH, icon,
        },
        tooltip::{build_complex_tooltip, build_tooltip},
    },
    global_actions::Search,
};
use cntp_i18n::tr;
use gpui::{prelude::FluentBuilder, *};
use meliora_library::scan::ScanEvent;
use meliora_playback::thread::PlaybackState;
use meliora_settings::{Settings, SettingsGlobal, save_settings};

/// Stop left-press from bubbling to the draggable titlebar while preserving
/// the control's own `on_click` handler.
fn swallow_titlebar_drag(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

fn chrome_is_dark(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    if bg.alpha == 0.0 {
        0.2126 * theme.text.red + 0.7152 * theme.text.green + 0.0722 * theme.text.blue > 0.5
    } else {
        0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
    }
}

/// ListenFree `RoundIconButton` / `TopGlyph` circular 32×32 top-bar icon button.
fn header_round_button(
    id: &'static str,
    icon_path: &'static str,
    tooltip: SharedString,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let dark = chrome_is_dark(theme);
    div()
        .id(id)
        .size(px(TOOLBAR_CONTROL_HEIGHT))
        .rounded_full()
        .border_1()
        .border_color(rgba(0x00_00_00_00))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .occlude()
        .tooltip(build_tooltip(tooltip))
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(move |el| meliora_ui_core::glass::droplet_hover(el, dark))
                .active(move |el| meliora_ui_core::glass::droplet_active(el, dark))
        })
        .when(!enabled, |this| this.opacity(0.35).cursor_default())
        .child(icon(icon_path).size(ICON_MD).text_color(theme.text))
}

// ─── 导航按钮（后退/前进） ───────────────────────────────────────────────

/// 一个前进/后退箭头，接线为把它的消息发进导航历史。
fn nav_switch_button(
    id: &'static str,
    icon_path: &'static str,
    message: ViewSwitchMessage,
    tooltip: SharedString,
    can_go: bool,
    vsm: &Entity<NavigationHistory>,
    theme: &Theme,
) -> impl IntoElement {
    let btn = header_round_button(id, icon_path, tooltip, can_go, theme);
    if can_go {
        let vsm = vsm.clone();
        btn.on_click(move |_, _, cx| {
            if message == ViewSwitchMessage::Back {
                if *cx.global::<Models>().settings_open.read(cx) {
                    crate::ui::settings::close_settings(cx);
                    return;
                }
                if crate::ui::library::album_view::mosaic_host::close_top(cx) {
                    return;
                }
            }
            vsm.update(cx, |_, cx| cx.emit(message));
        })
        .into_any_element()
    } else {
        btn.into_any_element()
    }
}

/// Original `AppShell.qml:1058-1067` `globalBackButton`:
/// single 32×32 chevron-left button at `x: 20` inside `topBar`, visible only
/// when `can_go_back`, preserving a fixed slot so `searchField` remains anchored
/// at `topBar.x + 60` (`20 + 32 + 8`).
#[derive(IntoElement)]
pub struct NavButtons {}

impl RenderOnce for NavButtons {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = crate::ui::library::album_view::mosaic_host::chrome_theme(cx);
        let vsm = cx.global::<Models>().switcher_model.clone();
        let settings_open = *cx.global::<Models>().settings_open.read(cx);
        let can_go_back = settings_open
            || vsm.read(cx).can_go_back()
            || crate::ui::library::album_view::mosaic_host::can_close(cx);

        div()
            .w(px(TOOLBAR_CONTROL_HEIGHT))
            .h(px(TOOLBAR_CONTROL_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when(can_go_back, |slot| {
                slot.child(nav_switch_button(
                    "back",
                    LISTENFREE_CHEVRON_LEFT,
                    ViewSwitchMessage::Back,
                    tr!("ACTION_GO_BACK").into(),
                    true,
                    &vsm,
                    &theme,
                ))
            })
    }
}

pub fn nav_buttons() -> impl IntoElement {
    NavButtons {}
}

#[cfg(not(target_os = "macos"))]
#[derive(Clone, Copy)]
enum TrafficAction {
    Minimize,
    Maximize,
    Close,
}

#[cfg(not(target_os = "macos"))]
fn traffic_button(action: TrafficAction, reveal_glyph: bool, window: &Window) -> impl IntoElement {
    let is_maximized = window.is_maximized();
    let (id, control_area, glyph, fill, border, tooltip_text) = match action {
        TrafficAction::Minimize => (
            "win-minimize",
            WindowControlArea::Min,
            MINUS,
            rgb(0x2fc866),
            rgb(0x259c50),
            SharedString::from(tr!("WINDOW_MINIMIZE", "Minimize")),
        ),
        TrafficAction::Maximize => {
            let glyph = if is_maximized { MINIMIZE } else { MAXIMIZE };
            let tip = if is_maximized {
                tr!("WINDOW_RESTORE", "Restore")
            } else {
                tr!("WINDOW_MAXIMIZE", "Maximize")
            };
            (
                "win-maximize",
                WindowControlArea::Max,
                glyph,
                rgb(0xffbf18),
                rgb(0xc79513),
                SharedString::from(tip),
            )
        }
        TrafficAction::Close => (
            "win-close",
            WindowControlArea::Close,
            CROSS,
            rgb(0xff5f57),
            rgb(0xc74a44),
            SharedString::from(tr!("CLOSE")),
        ),
    };

    div()
        .id(id)
        .w(px(TRAFFIC_HIT_WIDTH))
        .h(px(TOOLBAR_CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(control_area)
        .tooltip(build_tooltip(tooltip_text))
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .on_click(move |_, window, cx| match action {
            TrafficAction::Minimize => {
                window.minimize_window();
            }
            TrafficAction::Maximize => {
                window.zoom_window();
            }
            TrafficAction::Close => {
                meliora_ui_core::request_tray_close(window, cx);
            }
        })
        .child(
            div()
                .size(px(TRAFFIC_DOT_SIZE))
                .rounded_full()
                .bg(fill)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_center()
                .when(reveal_glyph, |dot| {
                    dot.child(icon(glyph).size(px(9.0)).text_color(rgba(0x000000b8)))
                }),
        )
}

#[cfg(not(target_os = "macos"))]
pub(super) fn traffic_cluster(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let traffic_hover = window.use_keyed_state("top-traffic-hover", cx, |_, _| false);
    let reveal_glyph = *traffic_hover.read(cx);

    div()
        .id("top-traffic-cluster")
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(TRAFFIC_BUTTON_GAP))
        .occlude()
        .on_hover(move |hover, _, cx| {
            if *traffic_hover.read(cx) != *hover {
                traffic_hover.write(cx, *hover);
            }
        })
        // ListenFree WindowTrafficButton order: Minimize → Maximize → Close.
        .child(traffic_button(
            TrafficAction::Minimize,
            reveal_glyph,
            window,
        ))
        .child(traffic_button(
            TrafficAction::Maximize,
            reveal_glyph,
            window,
        ))
        .child(traffic_button(TrafficAction::Close, reveal_glyph, window))
}

fn library_filter_scope(cx:&App)->Option<ViewSwitchMessage>{
    let route=cx.global::<Models>().switcher_model.read(cx).current();
    match route{
        ViewSwitchMessage::Albums|ViewSwitchMessage::Tracks|ViewSwitchMessage::Artists=>Some(route),
        ViewSwitchMessage::Release(id,_)=>Some(ViewSwitchMessage::Release(id,None)),
        ViewSwitchMessage::Artist(id)=>Some(ViewSwitchMessage::Artist(id)),
        ViewSwitchMessage::Playlist(id)=>Some(ViewSwitchMessage::Playlist(id)),
        #[cfg(feature="online_sources")]
        ViewSwitchMessage::OnlineCollection(..)=>Some(route),
        _=>None,
    }
}
fn is_chinese(cx: &App) -> bool {
    let language = &cx.global::<SettingsGlobal>().model.read(cx).interface.language;
    language.is_empty() || language.starts_with("zh")
}

fn settings_filter_placeholder(cx: &App) -> SharedString {
    if is_chinese(cx) {
        "在设置中搜索".into()
    } else {
        "Search in Settings".into()
    }
}

fn my_lists_filter_placeholder(cx: &App) -> SharedString {
    if is_chinese(cx) {
        "在我的收藏中搜索".into()
    } else {
        "Search in My Favorites".into()
    }
}

#[cfg(feature = "online_sources")]
fn online_filter_placeholder(cx: &App) -> SharedString {
    let cn = is_chinese(cx);
    match cx.global::<Models>().switcher_model.read(cx).current() {
        ViewSwitchMessage::OnlineDiscover => {
            if cn { "在发现中搜索".into() } else { "Search in Discover".into() }
        }
        ViewSwitchMessage::OnlinePlaylists => {
            if cn { "在歌单中搜索".into() } else { "Search in Playlists".into() }
        }
        ViewSwitchMessage::Radio => {
            if cn { "在电台中搜索".into() } else { "Search in Radio".into() }
        }
        ViewSwitchMessage::OnlineSearch => {
            if cn { "在在线音乐中搜索".into() } else { "Search in Online Music".into() }
        }
        _ => {
            if cn { "在发现中搜索".into() } else { "Search in Discover".into() }
        }
    }
}

fn fallback_search_placeholder(cx: &App) -> SharedString {
    let cn = is_chinese(cx);
    if *cx.global::<Models>().settings_open.read(cx) {
        return settings_filter_placeholder(cx);
    }
    match cx.global::<Models>().switcher_model.read(cx).current() {
        ViewSwitchMessage::Files => {
            if cn { "在文件中搜索".into() } else { "Search in Files".into() }
        }
        #[cfg(feature = "kugou")]
        ViewSwitchMessage::KugouRanks => {
            if cn { "在发现中搜索".into() } else { "Search in Discover".into() }
        }
        #[cfg(feature = "kugou")]
        ViewSwitchMessage::KugouPlaylists => {
            if cn { "在歌单中搜索".into() } else { "Search in Playlists".into() }
        }
        _ => {
            if cn { "在音乐库中搜索".into() } else { "Search in Library".into() }
        }
    }
}

fn album_filter_placeholder(cx:&App)->SharedString {
    let cn = is_chinese(cx);
    match (library_filter_scope(cx),cn) {
        (Some(route @ (ViewSwitchMessage::Release(..)|ViewSwitchMessage::Artist(..)|ViewSwitchMessage::Playlist(..))),_)=>{
            let nav=cx.global::<Models>().switcher_model.read(cx);
            let title=nav.route_title(route).filter(|t|!t.is_empty()).unwrap_or(match (route,cn){
                (ViewSwitchMessage::Artist(_),true)=>"艺术家",(ViewSwitchMessage::Artist(_),false)=>"Artist",
                (ViewSwitchMessage::Playlist(_),true)=>"歌单",(ViewSwitchMessage::Playlist(_),false)=>"Playlist",
                (_,true)=>"专辑",(_,false)=>"Album",
            });
            if cn {format!("在{title}中搜索").into()}else{format!("Search in {title}").into()}
        }
        #[cfg(feature="online_sources")]
        (Some(route @ ViewSwitchMessage::OnlineCollection(_,kind)),_)=>{
            use meliora_ui_core::navigation::OnlineCollectionKind;
            let nav=cx.global::<Models>().switcher_model.read(cx);
            let fallback=match (kind,cn){
                (OnlineCollectionKind::Album,true)=>"专辑",(OnlineCollectionKind::Album,false)=>"Album",
                (OnlineCollectionKind::Playlist,true)=>"歌单",(OnlineCollectionKind::Playlist,false)=>"Playlist",
            };
            let title=nav.route_title(route).filter(|t|!t.is_empty()).unwrap_or(fallback);
            if cn {format!("在{title}中搜索").into()}else{format!("Search in {title}").into()}
        }
        (Some(ViewSwitchMessage::Tracks),true)=>"在歌曲中搜索".into(),
        (Some(ViewSwitchMessage::Tracks),false)=>"Search in Songs".into(),
        (Some(ViewSwitchMessage::Artists),true)=>"在艺术家中搜索".into(),
        (Some(ViewSwitchMessage::Artists),false)=>"Search in Artists".into(),
        (_,true)=>"在专辑中搜索".into(),(_,false)=>"Search in Albums".into(),
    }
}

pub struct Header {
    scan_status: Entity<ScanStatus>,
    settings: Entity<Settings>,
    settings_filter: Entity<TextInput>,
    settings_focus_observers: Option<(Subscription, Subscription)>,
    local_filter: Entity<TextInput>,
    local_focus_observers: Option<(Subscription, Subscription)>,
    album_filter: Entity<TextInput>,
    #[cfg(feature = "online_sources")]
    online_filter: Entity<TextInput>,
    #[cfg(feature = "online_sources")]
    online_focus_observers: Option<(Subscription, Subscription)>,
    #[cfg(feature="online_sources")]
    suggestion_state: SuggestionState,

    local_suggestion_scope:Option<ViewSwitchMessage>,
    local_suggestion_query:String,
    local_suggestion_rows:Vec<String>,
    local_suggestion_index:Option<usize>,
    local_suggestion_fade:Option<std::time::Instant>,
    local_suggestion_spring:SearchCapsuleSpring,
    album_focus_observers: Option<(Subscription,Subscription)>,
    search_width_motion: (f32,f32,std::time::Instant),
}

/// Smooth, strictly monotonic time-based OutCubic ease-out tween for the
/// unified search capsule (160ms scaled by `motion_duration_ms`, zero
/// overshoot, smooth mid-flight reversal from the current height).
struct SearchCapsuleSpring {
    current: f32,
    from: f32,
    target: f32,
    started: Option<std::time::Instant>,
    duration_ms: f32,
}
impl Default for SearchCapsuleSpring {
    fn default() -> Self {
        Self {
            current: 0.0,
            from: 0.0,
            target: 0.0,
            started: None,
            duration_ms: 160.0,
        }
    }
}
impl SearchCapsuleSpring {
    fn reset(&mut self) {
        *self = Self::default();
    }
    fn is_open(&self) -> bool {
        self.current > 0.25
    }
    fn set_duration_ms(&mut self, duration_ms: u64) {
        self.duration_ms = duration_ms as f32;
    }
    fn advance(&mut self, now: std::time::Instant) -> bool {
        let Some(start) = self.started else {
            return false;
        };
        if self.duration_ms <= 0.0 {
            self.current = self.target;
            self.from = self.target;
            self.started = None;
            return false;
        }
        let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.current = (self.from + (self.target - self.from) * eased).max(0.0);
        if t >= 1.0 || (self.target - self.current).abs() < 0.05 {
            self.current = self.target;
            self.from = self.target;
            self.started = None;
            false
        } else {
            true
        }
    }
    fn sample(&mut self, now: std::time::Instant, target: f32, reduced: bool) -> (f32, bool) {
        let goal = if target.is_finite() {
            target.max(0.0)
        } else {
            0.0
        };
        if reduced || self.duration_ms <= 0.0 {
            self.current = goal;
            self.from = goal;
            self.target = goal;
            self.started = None;
            return (goal, false);
        }
        if (self.target - goal).abs() > 0.05 {
            let _ = self.advance(now);
            if (self.current - goal).abs() < 0.05 {
                self.current = goal;
                self.from = goal;
                self.target = goal;
                self.started = None;
                return (goal, false);
            }
            self.from = self.current;
            self.target = goal;
            self.started = Some(now);
            return (self.current, true);
        }
        if self.started.is_some() {
            let moving = self.advance(now);
            return (self.current, moving);
        }
        if (self.current - goal).abs() < 0.05 {
            self.current = goal;
            self.from = goal;
            self.target = goal;
            return (goal, false);
        }
        self.from = self.current;
        self.target = goal;
        self.started = Some(now);
        (self.current, true)
    }
}
#[cfg(test)]
mod search_capsule_tests {
    use super::SearchCapsuleSpring;
    use std::time::{Duration, Instant};

    #[test]
    fn eases_monotonically_reverses_mid_flight_and_snaps_when_reduced() {
        let t0 = Instant::now();
        let mut spring = SearchCapsuleSpring::default();

        // Idle target 0 does not animate.
        assert_eq!(spring.sample(t0, 0.0, false), (0.0, false));

        // Expand from 0 -> 296 over 160ms OutCubic: strictly monotonic, zero overshoot.
        assert_eq!(spring.sample(t0, 296.0, false), (0.0, true));
        let mut prev = 0.0;
        for ms in [16, 32, 48, 64, 80, 112, 144] {
            let (h, moving) = spring.sample(t0 + Duration::from_millis(ms), 296.0, false);
            assert!(moving, "expected moving at {ms}ms");
            assert!(h > prev && h < 296.0, "expected {prev} < {h} < 296 at {ms}ms");
            prev = h;
        }
        assert_eq!(
            spring.sample(t0 + Duration::from_millis(160), 296.0, false),
            (296.0, false)
        );

        // Clean mid-flight reversal from current height with zero jump.
        let mut rev = SearchCapsuleSpring::default();
        assert_eq!(rev.sample(t0, 296.0, false), (0.0, true));
        let mid_t = t0 + Duration::from_millis(80);
        let (mid_h, moving) = rev.sample(mid_t, 296.0, false);
        assert!(moving && mid_h > 200.0 && mid_h < 296.0);
        assert_eq!(rev.sample(mid_t, 0.0, false), (mid_h, true));
        let mut dec_prev = mid_h;
        for ms in [20, 60, 100, 140] {
            let (h, moving) = rev.sample(mid_t + Duration::from_millis(ms), 0.0, false);
            assert!(moving);
            assert!(h < dec_prev && h > 0.0, "expected 0 < {h} < {dec_prev} at +{ms}ms");
            dec_prev = h;
        }
        assert_eq!(
            rev.sample(mid_t + Duration::from_millis(160), 0.0, false),
            (0.0, false)
        );

        // Instant snap when reduced motion is enabled.
        let mut snap = SearchCapsuleSpring::default();
        assert_eq!(snap.sample(t0, 296.0, true), (296.0, false));
        assert_eq!(snap.sample(t0 + Duration::from_millis(16), 0.0, true), (0.0, false));
    }
}

#[cfg(feature="online_sources")]
#[derive(Default)]
struct SuggestionState {
    focused:bool,
    generation:u64,
    pending:Option<tokio::task::AbortHandle>,
    provider:Option<meliora_core::online_sources::catalog_search::CatalogProvider>,
    rows:Vec<String>,
    selected:Option<usize>,
    spring:SearchCapsuleSpring,
    fade_started:Option<std::time::Instant>,
}
#[cfg(feature="online_sources")]
impl SuggestionState {
    fn clear(&mut self){
        self.generation=self.generation.wrapping_add(1);
        if let Some(task)=self.pending.take(){task.abort();}
        self.provider=None;self.rows.clear();self.selected=None;self.fade_started=None;
    }
    fn visible(&self,cx:&App)->bool{
        self.focused && !self.rows.is_empty() && self.provider.is_some()
            && self.provider==crate::ui::search::online_catalog::suggestion_provider(cx)
    }
    fn step(&mut self,down:bool){
        if self.rows.is_empty(){return;}
        let index=if down{self.selected.map_or(0,|i|(i+1).min(self.rows.len()-1))}
            else{self.selected.map_or(0,|i|i.saturating_sub(1))};
        self.selected=Some(index);
    }
}
#[cfg(feature="online_sources")]
impl Drop for SuggestionState{
    fn drop(&mut self){if let Some(task)=self.pending.take(){task.abort();}}
}

impl Header {
    /// AppShell.qml searchField.width uses 210/244 logical px, 320 ms OutCubic
    /// scaled by the global AppTheme motion rhythm.
    fn mosaic_search_width(&mut self, focused:bool, window:&mut Window,cx:&App)->f32 {
        let wanted=if focused {244.} else {210.};
        let duration_ms=if crate::ui::util::reduced_motion_enabled(cx) {
            0
        } else {
            crate::ui::util::motion_duration_ms(cx, 320)
        };
        if duration_ms==0 {
            self.search_width_motion=(wanted,wanted,std::time::Instant::now());
            return wanted;
        }
        let now=std::time::Instant::now();
        let (from,target,started)=self.search_width_motion;
        let t=if from==target {
            1.0
        } else {
            (now.saturating_duration_since(started).as_secs_f32()*1000.0/duration_ms as f32).clamp(0.,1.)
        };
        let current=if t>=1. {target} else {from+(target-from)*(1.-(1.-t).powi(3))};
        if target!=wanted {
            self.search_width_motion=(current,wanted,now);
            window.request_animation_frame();
        } else if t<1. {
            window.request_animation_frame();
        } else if from!=target {
            self.search_width_motion=(target,target,now);
        }
        current
    }

    pub fn album_filter_is_focused(&self, window:&Window, cx:&App)->bool {
        (*cx.global::<Models>().settings_open.read(cx) && self.settings_filter.read(cx).focus_handle(cx).is_focused(window))
            || (library_filter_scope(cx).is_some() && self.album_filter.read(cx).focus_handle(cx).is_focused(window))
            || (cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::MyLists && self.local_filter.read(cx).focus_handle(cx).is_focused(window))
    }
    pub(crate) fn library_focus_handle(&self,cx:&App)->Option<FocusHandle>{
        if library_filter_scope(cx).is_some(){return Some(self.album_filter.read(cx).focus_handle(cx));}
        if cx.global::<Models>().switcher_model.read(cx).current()==ViewSwitchMessage::MyLists{return Some(self.local_filter.read(cx).focus_handle(cx));}
        None
    }
    /// Original current-route search field, including Settings and online collection
    /// detail filters hosted by the unified top-bar search input.
    pub(crate) fn route_search_focus(&self,cx:&App)->Option<FocusHandle>{
        if *cx.global::<Models>().settings_open.read(cx) {
            return Some(self.settings_filter.read(cx).focus_handle(cx));
        }
        if let Some(focus)=self.library_focus_handle(cx){return Some(focus);}
        #[cfg(feature="online_sources")]
        if crate::ui::search::online_catalog::is_scope(cx)||crate::ui::library::radio_host::is_scope(cx){
            return Some(self.online_focus_handle(cx));
        }
        None
    }
    #[cfg(feature = "online_sources")]
    pub(crate) fn online_focus_handle(&self,cx:&App)->FocusHandle {
        self.online_filter.read(cx).focus_handle(cx)
    }
    pub fn online_filter_is_focused(&self,window:&Window,cx:&App)->bool{
        #[cfg(feature="online_sources")]
        { (crate::ui::search::online_catalog::is_scope(cx)||crate::ui::library::radio_host::is_scope(cx))
            && self.online_filter.read(cx).focus_handle(cx).is_focused(window) }
        #[cfg(not(feature="online_sources"))]
        {let _=(window,cx);false}
    }
    #[cfg(feature="online_sources")]
    fn request_suggestions(&mut self,raw:&str,cx:&mut Context<Self>){
        use meliora_core::online_sources::catalog_search;
        self.suggestion_state.clear();
        cx.notify();
        if !self.suggestion_state.focused || !catalog_search::valid_suggestion_query(raw){return;}
        let Some(provider)=crate::ui::search::online_catalog::suggestion_provider(cx) else{return;};
        let query=raw.trim().to_owned();
        let generation=self.suggestion_state.generation;
        let sent=query.clone();
        let task=meliora_core::RUNTIME.spawn(async move{
            tokio::time::sleep(std::time::Duration::from_millis(180)).await;
            catalog_search::suggestions(provider,&sent).await
        });
        self.suggestion_state.pending=Some(task.abort_handle());
        self.suggestion_state.provider=Some(provider);
        cx.spawn(async move|this,cx|{
            let rows=task.await.ok().and_then(Result::ok).unwrap_or_default();
            let _=this.update(cx,|this,cx|{
                if this.suggestion_state.generation!=generation ||
                    !this.suggestion_state.focused ||
                    crate::ui::search::online_catalog::suggestion_provider(cx)!=Some(provider) ||
                    this.online_filter.read(cx).content.trim()!=query{return;}
                this.suggestion_state.pending=None;
                this.suggestion_state.fade_started=(!rows.is_empty()).then(std::time::Instant::now);
                this.suggestion_state.rows=rows;
                this.suggestion_state.selected=None;
                cx.notify();
            });
        }).detach();
    }
    #[cfg(feature="online_sources")]
    fn submit_online(&mut self,chosen:Option<String>,window:&mut Window,cx:&mut Context<Self>){
        let query=chosen.or_else(||{
            self.suggestion_state.visible(cx).then(||self.suggestion_state.selected.and_then(|i|self.suggestion_state.rows.get(i).cloned())).flatten()
        }).unwrap_or_else(||self.online_filter.read(cx).content.to_string());
        self.suggestion_state.clear();
        if crate::ui::library::radio_host::is_scope(cx){crate::ui::library::radio_host::filter_text(&query,cx);}
        else {
            let query = query.trim();
            if self.online_filter.read(cx).content.as_ref() != query {
                self.online_filter.update(cx, |input,cx| input.set_value(cx,query.to_owned().into()));
            }
            crate::ui::search::online_catalog::submit(query,cx);
        }
        window.blur();
        cx.notify();
    }
    #[cfg(feature="online_sources")]
    fn online_input_action(&mut self,action:EnrichedInputAction,window:&mut Window,cx:&mut Context<Self>){
        match action{
            EnrichedInputAction::Accept=>self.submit_online(None,window,cx),
            EnrichedInputAction::Next|EnrichedInputAction::Previous=>{
                if self.suggestion_state.visible(cx){self.suggestion_state.step(matches!(action,EnrichedInputAction::Next));cx.notify();}
            }
        }
    }
    fn local_suggestions_visible(&self,cx:&App)->bool {
        let nav=cx.global::<Models>().switcher_model.read(cx);
        library_filter_scope(cx)==self.local_suggestion_scope
            && self.local_suggestion_scope.is_some()
            && !self.local_suggestion_rows.is_empty()
            && self.local_suggestion_scope.is_some_and(|scope|nav.route_filter(scope)==self.local_suggestion_query)
    }
    fn submit_library_filter(&mut self,chosen:Option<String>,window:&mut Window,cx:&mut Context<Self>){
        let Some(scope)=library_filter_scope(cx) else{return;};
        let query=chosen.or_else(||self.local_suggestions_visible(cx).then(||self.local_suggestion_index.and_then(|i|self.local_suggestion_rows.get(i).cloned())).flatten())
            .unwrap_or_else(||self.album_filter.read(cx).content.trim().to_owned());
        let nav=cx.global::<Models>().switcher_model.clone();
        nav.update(cx,|nav,cx|{if nav.set_route_filter(scope,&query){cx.notify();}});
        self.album_filter.update(cx,|input,cx|input.set_value(cx,query.into()));
        self.local_suggestion_index=None;
        window.blur();
        cx.notify();
    }
    fn local_input_action(&mut self,action:EnrichedInputAction,window:&mut Window,cx:&mut Context<Self>){
        match action {
            EnrichedInputAction::Accept=>self.submit_library_filter(None,window,cx),
            EnrichedInputAction::Next|EnrichedInputAction::Previous=>{
                if self.local_suggestions_visible(cx){
                    let last=self.local_suggestion_rows.len()-1;
                    let i=if matches!(action,EnrichedInputAction::Next){self.local_suggestion_index.map_or(0,|i|(i+1).min(last))}
                    else{self.local_suggestion_index.map_or(0,|i|i.saturating_sub(1))};
                    self.local_suggestion_index=Some(i);cx.notify();
                }
            }
        }
    }
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let animated_sidebar_width = cx.global::<Models>().animated_sidebar_width.clone();
            cx.observe(&animated_sidebar_width, |_, _, cx| cx.notify())
                .detach();

            let sidebar_collapsed = cx.global::<Models>().sidebar_collapsed.clone();
            cx.observe(&sidebar_collapsed, |_, _, cx| cx.notify())
                .detach();

            // Observe navigation history so Back/Forward disabled states stay fresh.
            let nav_model = cx.global::<Models>().switcher_model.clone();
            let settings_focus = cx.focus_handle();
            let settings_placeholder = settings_filter_placeholder(cx);
            let settings_filter = TextInput::new(
                cx,
                settings_focus,
                None,
                Some(settings_placeholder),
                None,
            );
            let settings_filter_model = cx.global::<Models>().settings_filter.clone();
            let settings_filter_for_sub = settings_filter_model.clone();
            cx.subscribe(
                &settings_filter,
                move |_: &mut Header, _, text: &SharedString, cx| {
                    let value = text.to_string();
                    if *settings_filter_for_sub.read(cx) != value {
                        settings_filter_for_sub.update(cx, |f, cx| {
                            *f = value;
                            cx.notify();
                        });
                    }
                },
            )
            .detach();
            cx.observe(&settings_filter_model, |this: &mut Header, filter, cx| {
                let value = filter.read(cx).clone();
                if this.settings_filter.read(cx).content.as_ref() != value.as_str() {
                    this.settings_filter
                        .update(cx, |input, cx| input.set_value(cx, value.into()));
                }
                cx.notify();
            })
            .detach();

            let filter_focus = cx.focus_handle();
            let local_placeholder = my_lists_filter_placeholder(cx);
            let local_filter = TextInput::new(
                cx,
                filter_focus,
                None,
                Some(local_placeholder),
                None,
            );
            let nav_for_filter = nav_model.clone();
            cx.subscribe(
                &local_filter,
                move |_: &mut Header, _, text: &SharedString, cx| {
                    nav_for_filter.update(cx, |nav, cx| {
                        if nav.current() == ViewSwitchMessage::MyLists
                            && nav.set_route_filter(ViewSwitchMessage::MyLists, text.as_ref())
                        {
                            cx.notify();
                        }
                    });
                },
            )
            .detach();
            cx.observe(&nav_model, |this: &mut Header, nav, cx| {
                if nav.read(cx).current() == ViewSwitchMessage::MyLists {
                    let value = nav.read(cx).route_filter(ViewSwitchMessage::MyLists);
                    if this.local_filter.read(cx).content.as_ref().trim() != value {
                        let value: SharedString = value.to_owned().into();
                        this.local_filter
                            .update(cx, |input, cx| input.set_value(cx, value));
                    }
                }
                cx.notify();
            })
            .detach();

            let afocus=cx.focus_handle();
            let placeholder=album_filter_placeholder(cx);
            let weak=cx.weak_entity();
            let album_filter=TextInput::new(cx,afocus,None,Some(placeholder),Some(Box::new(move|action,window,cx|{
                let weak=weak.clone();
                window.defer(cx,move|window,cx|{let _=weak.update(cx,|this,cx|this.local_input_action(action,window,cx));});
            })));
            let afnav=nav_model.clone();
            cx.subscribe(&album_filter,move |this:&mut Header,_,text:&SharedString,cx|{
                if let Some(scope)=library_filter_scope(cx){
                    this.local_suggestion_index=None;
                    afnav.update(cx,|nav,cx|{if nav.set_route_filter(scope,text.as_ref()){cx.notify();}});
                }
            }).detach();
            cx.observe(&nav_model,|this:&mut Header,nav,cx|{
                let scope=library_filter_scope(cx);
                if let Some(scope)=scope {
                    let query=nav.read(cx).route_filter(scope).to_owned();
                    let rows=nav.read(cx).route_suggestions(scope).to_vec();
                    if this.local_suggestion_scope!=Some(scope) || this.local_suggestion_query!=query || this.local_suggestion_rows!=rows {
                        this.local_suggestion_scope=Some(scope);this.local_suggestion_query=query.clone();
                        this.local_suggestion_rows=rows;
                        this.local_suggestion_index=None;
                        this.local_suggestion_fade=(!this.local_suggestion_rows.is_empty()).then(std::time::Instant::now);
                    }
                    let placeholder=album_filter_placeholder(cx);
                    this.album_filter.update(cx,|input,cx|input.set_placeholder(cx,placeholder));
                    if this.album_filter.read(cx).content.as_ref().trim()!=query {
                        this.album_filter.update(cx,|input,cx|input.set_value(cx,query.into()));
                    }
                }else{
                    this.local_suggestion_scope=None;this.local_suggestion_rows.clear();
                    this.local_suggestion_index=None;this.local_suggestion_spring.reset();
                }
                cx.notify();
            }).detach();
            #[cfg(feature = "online_sources")]
            let online_filter = {
                let weak=cx.weak_entity();
                let focus=cx.focus_handle();
                let placeholder=online_filter_placeholder(cx);
                let input=TextInput::new(cx,focus,None,Some(placeholder),
                    Some(Box::new(move |action,window,cx| {
                        let weak=weak.clone();
                        // The input may still be borrowed by its own action handler.
                        window.defer(cx,move|window,cx|{let _=weak.update(cx,|this,cx|this.online_input_action(action,window,cx));});
                    })));
                cx.subscribe(&input,move |this:&mut Header,_,text:&SharedString,cx| {
                    if crate::ui::library::radio_host::is_scope(cx) { crate::ui::library::radio_host::filter_text(text.as_ref(),cx); }
                    else{this.request_suggestions(text.as_ref(),cx);}
                }).detach();
                input
            };
            #[cfg(feature = "online_sources")]
            cx.observe(&nav_model,|this:&mut Header,nav,cx| {
                this.suggestion_state.clear();
                let placeholder = online_filter_placeholder(cx);
                this.online_filter.update(cx,|input,cx|input.set_placeholder(cx,placeholder));
                if nav.read(cx).current()==ViewSwitchMessage::Radio {
                    let query=crate::ui::library::radio_host::current_query(cx).unwrap_or_default();
                    if this.online_filter.read(cx).content.as_ref()!=query { this.online_filter.update(cx,|input,cx|input.set_value(cx,query.into())); }
                } else if nav.read(cx).current()==ViewSwitchMessage::OnlinePlaylists {
                    // AppShell.qml:173–186. Returning to the directory restores
                    // the unfiltered page, never the submitted search text.
                    if !this.online_filter.read(cx).content.is_empty() {
                        this.online_filter.update(cx,|input,cx|input.set_value(cx,SharedString::default()));
                    }
                } else if nav.read(cx).current()==ViewSwitchMessage::OnlineSearch {
                    if let Some(query)=crate::ui::search::online_catalog::current_query(cx) {
                        if this.online_filter.read(cx).content.as_ref()!=query {
                            this.online_filter.update(cx,|input,cx|input.set_value(cx,query.into()));
                        }
                    }
                }
                cx.notify();
            }).detach();
            // Observe settings so the top-right Theme button flips MOON/SUN immediately.
            let settings = cx.global::<SettingsGlobal>().model.clone();
            cx.observe(&settings, |this:&mut Header, _, cx| {
                let placeholder=album_filter_placeholder(cx);
                this.album_filter.update(cx,|input,cx| input.set_placeholder(cx,placeholder));
                let my_lists_placeholder = my_lists_filter_placeholder(cx);
                this.local_filter.update(cx, |input, cx| input.set_placeholder(cx, my_lists_placeholder));
                let settings_placeholder = settings_filter_placeholder(cx);
                this.settings_filter.update(cx, |input, cx| input.set_placeholder(cx, settings_placeholder));
                #[cfg(feature="online_sources")]
                {
                    let placeholder = online_filter_placeholder(cx);
                    this.online_filter.update(cx,|input,cx|input.set_placeholder(cx,placeholder));
                }
                cx.notify();
            }).detach();
            if let Some(host)=crate::ui::library::album_view::mosaic_host::host(cx) {
                cx.observe(&host,|_,_,cx|cx.notify()).detach();
            }
            let playback_info = cx.global::<PlaybackInfo>();
            let lyric_line = playback_info.current_lyric_line.clone();
            let playback_state = playback_info.playback_state.clone();
            let settings_open = cx.global::<Models>().settings_open.clone();
            cx.observe(&settings_open, |this: &mut Header, open, cx| {
                if !*open.read(cx) {
                    let filter = cx.global::<Models>().settings_filter.clone();
                    if !filter.read(cx).is_empty() {
                        filter.update(cx, |f, cx| {
                            f.clear();
                            cx.notify();
                        });
                    }
                    if !this.settings_filter.read(cx).content.is_empty() {
                        this.settings_filter.update(cx, |input, cx| {
                            input.set_value(cx, SharedString::default());
                        });
                    }
                }
                cx.notify();
            })
            .detach();
            cx.observe(&lyric_line, |_, _, cx| cx.notify()).detach();
            cx.observe(&playback_state, |_, _, cx| cx.notify()).detach();
            cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
            meliora_ui_core::canvas_background::observe_palette(cx, |_, cx| cx.notify()).detach();

            Self {
                scan_status: ScanStatus::new(cx),
                settings,
                settings_filter,
                settings_focus_observers: None,
                local_filter,
                local_focus_observers: None,
                album_filter,
                #[cfg(feature = "online_sources")]
                online_filter,
                #[cfg(feature = "online_sources")]
                online_focus_observers: None,
                #[cfg(feature="online_sources")]
                suggestion_state:SuggestionState::default(),
                local_suggestion_scope:None,local_suggestion_query:String::new(),local_suggestion_rows:Vec::new(),
                local_suggestion_index:None,local_suggestion_fade:None,local_suggestion_spring:SearchCapsuleSpring::default(),
                album_focus_observers: None,
                search_width_motion: (210.,210.,std::time::Instant::now()),
            }
        })
    }
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Header);
        let settings_open = *cx.global::<Models>().settings_open.read(cx);
        let mosaic=crate::ui::library::album_view::mosaic_host::mosaic_active(cx);
        #[cfg(feature = "online_sources")]
        let online_active=!settings_open && (crate::ui::search::online_catalog::is_scope(cx)||crate::ui::library::radio_host::is_scope(cx));
        #[cfg(not(feature = "online_sources"))]
        let online_active=false;
        let library_active=!settings_open && library_filter_scope(cx).is_some();
        let my_lists_active = !settings_open && cx.global::<Models>().switcher_model.read(cx).current() == ViewSwitchMessage::MyLists;
        let settings_focus = self.settings_filter.read(cx).focus_handle(cx);
        if self.settings_focus_observers.is_none() {
            self.settings_focus_observers = Some((
                cx.on_focus_in(&settings_focus, window, |_, _, cx| cx.notify()),
                cx.on_blur(&settings_focus, window, |_, _, cx| cx.notify()),
            ));
        }
        let settings_filter_focused = settings_open && settings_focus.is_focused(window);
        let local_focus = self.local_filter.read(cx).focus_handle(cx);
        if self.local_focus_observers.is_none() {
            self.local_focus_observers = Some((
                cx.on_focus_in(&local_focus, window, |_, _, cx| cx.notify()),
                cx.on_blur(&local_focus, window, |_, _, cx| cx.notify()),
            ));
        }
        let my_lists_focused = my_lists_active && local_focus.is_focused(window);
        if !settings_open && !library_active && !online_active && !my_lists_active {
            self.search_width_motion = (210., 210., std::time::Instant::now());
        }
        #[cfg(feature="online_sources")]
        if !online_active {self.suggestion_state.spring.reset();}
        let album_focus=self.album_filter.read(cx).focus_handle(cx);
        if self.album_focus_observers.is_none() {
            self.album_focus_observers=Some((cx.on_focus_in(&album_focus,window,|this,_,cx|{this.local_suggestion_fade=Some(std::time::Instant::now());cx.notify();}),cx.on_blur(&album_focus,window,|this,_,cx|{this.local_suggestion_index=None;cx.notify();})));
        }
        let mosaic_search_focused=library_active && album_focus.is_focused(window);
        #[cfg(feature = "online_sources")]
        let online_focused={
            let focus=self.online_filter.read(cx).focus_handle(cx);
            if self.online_focus_observers.is_none(){
                self.online_focus_observers=Some((
                    cx.on_focus_in(&focus,window,|this,_,cx|{
                        this.suggestion_state.focused=true;
                        let text=this.online_filter.read(cx).content.to_string();
                        this.request_suggestions(&text,cx);
                    }),
                    cx.on_blur(&focus,window,|this,_,cx|{
                        this.suggestion_state.focused=false;this.suggestion_state.clear();cx.notify();
                    })));
            }
            online_active && focus.is_focused(window)
        };
        #[cfg(not(feature = "online_sources"))]
        let online_focused=false;
        #[cfg(feature = "online_sources")]
        let online_keep_wide = online_focused
            || self.suggestion_state.visible(cx)
            || self.suggestion_state.spring.is_open();
        #[cfg(not(feature = "online_sources"))]
        let online_keep_wide = false;
        let online_width=if online_active{self.mosaic_search_width(online_keep_wide,window,cx)}else{210.};
        let theme=crate::ui::library::album_view::mosaic_host::chrome_theme(cx);
        let chrome_dark = chrome_is_dark(&theme);
        let decorations = window.window_decorations();
        let bg = cx.global::<Theme>().background_primary;
        let is_light = 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue >= 0.5;
        let collapsed = *cx.global::<Models>().sidebar_collapsed.read(cx);
        let sidebar_width = *cx.global::<Models>().animated_sidebar_width.read(cx);
        let viewport_width = f32::from(window.viewport_size().width);
        #[cfg(feature="online_sources")]
        let show_download=super::downloads::enabled(cx);
        #[cfg(not(feature="online_sources"))]
        let show_download=false;
        let metrics_width=viewport_width-if show_download {TOOLBAR_CONTROL_HEIGHT+HEADER_RIGHT_GAP}else{0.};

        #[cfg(not(target_os = "macos"))]
        let search_metrics =
            compute_header_search_metrics(metrics_width, f32::from(sidebar_width), true);
        #[cfg(target_os = "macos")]
        let search_metrics =
            compute_header_search_metrics(metrics_width, MACOS_TRAFFIC_LIGHT_SPACER, false);

        let local_keep_wide = mosaic_search_focused
            || (library_active
                && ((mosaic_search_focused && self.local_suggestions_visible(cx))
                    || self.local_suggestion_spring.is_open()));
        let filter_width = if settings_open || library_active || my_lists_active {
            super::library::sidebar::listenfree_navigation::compute_header_search_metrics_for_preferred(
                metrics_width,
                { #[cfg(target_os="macos")] {MACOS_TRAFFIC_LIGHT_SPACER} #[cfg(not(target_os="macos"))] {f32::from(sidebar_width)} },
                !cfg!(target_os="macos"),
                self.mosaic_search_width(
                    settings_filter_focused || local_keep_wide || my_lists_focused,
                    window,
                    cx,
                ),
            )
            .search_width
        } else {
            search_metrics.search_width
        };

        let settings_button = header_round_button(
            "open-settings",
            LISTENFREE_SETTINGS,
            tr!("SETTINGS").into(),
            true,
            &theme,
        )
        .when(settings_open, |b| {
            b.bg(theme.nav_button_active)
                .border_color(meliora_ui_core::glass::rim_border(chrome_dark))
        })
        .on_click(|_, _, cx| {
            crate::ui::settings::toggle_settings(cx);
        });

        // AppShell.qml:1089: `kind: shell.darkMode ? "moon" : "sun"`
        let theme_button = {
            let settings = self.settings.clone();
            let zh = {
                let lang = &self.settings.read(cx).interface.language;
                lang.is_empty() || lang.starts_with("zh")
            };
            let theme_tip: SharedString = match (zh, is_light) {
                (true, true) => "切换到夜间模式".into(),
                (true, false) => "切换到日间模式".into(),
                (false, true) => "Switch to Dark Mode".into(),
                (false, false) => "Switch to Light Mode".into(),
            };
            header_round_button(
                "toggle-theme",
                if is_light { LISTENFREE_SUN } else { LISTENFREE_MOON },
                theme_tip,
                true,
                &theme,
            )
            .on_click(move |ev, _, cx| {
                let appearance = cx.window_appearance();
                let mut transition: Option<(bool, bool)> = None;
                settings.update(cx, |s, cx| {
                    let currently_dark = meliora_ui_core::canvas_background::theme_setting_is_dark(
                        s.interface.theme.as_deref(),
                        appearance,
                    );
                    let next_dark = !currently_dark;
                    transition = Some((currently_dark, next_dark));
                    s.interface.theme =
                        Some(if next_dark { "dark" } else { LIGHT_THEME_ID }.to_string());
                    save_settings(cx, s);
                    cx.notify();
                });
                if let Some((from_dark, to_dark)) = transition {
                    meliora_ui_core::canvas_background::trigger_theme_transition(
                        cx,
                        ev.position(),
                        from_dark,
                        to_dark,
                    );
                }
            })
        };

        let artist_bg = crate::ui::library::artist_detail_view::artist_backdrop_active(cx);
        let sidebar_transparency = cfg!(windows)
            && self.settings.read(cx).interface.window_transparency_enabled
            && !mosaic
            && !artist_bg;
        let transparent_top = mosaic || artist_bg || meliora_ui_core::canvas_background::active(cx);
        let mut bar = div()
            .id("titlebar")
            .w_full()
            .min_h(px(TOOLBAR_HEIGHT))
            .max_h(px(TOOLBAR_HEIGHT))
            .when(!transparent_top && !sidebar_transparency, |el| {
                el.bg(theme.background_primary)
            })
            .when(mosaic, |el| el.occlude())
            .flex()
            .items_center()
            .flex_shrink_0()
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(not(target_os = "windows")), |this| {
                this.on_mouse_down(MouseButton::Left, move |ev, window, _| {
                    if ev.click_count != 2 {
                        window.start_window_move();
                    }
                })
                .on_click(|ev, window, _| {
                    if ev.click_count() == 2 {
                        window.zoom_window();
                    }
                })
            })
            .map(|el| match decorations {
                Decorations::Server => el,
                Decorations::Client { tiling } => el
                    .when(!(tiling.top || tiling.left), |d| {
                        d.rounded_tl(px(theme.radius_md))
                    })
                    .when(!(tiling.top || tiling.right), |d| {
                        d.rounded_tr(px(theme.radius_md))
                    }),
            });

        // Windows / Linux: sidebar-matched top-left brand collapse toggle (`AppShell.qml:856-884`).
        #[cfg(not(target_os = "macos"))]
        {
            let visuals = compute_sidebar_visuals(f32::from(sidebar_width), collapsed);
            let sidebar_collapsed_entity = cx.global::<Models>().sidebar_collapsed.clone();
            let toggle_tip = if collapsed {
                expand_sidebar_label()
            } else {
                collapse_sidebar_label()
            };

            let brand_strip_bg = if sidebar_transparency {
                Some(if !is_light {
                    rgba(0x14_1b_24_7a)
                } else {
                    rgba(0xf4_f7_fb_86)
                })
            } else if !transparent_top {
                Some(theme.background_primary)
            } else {
                None
            };
            bar = bar.child(
                div()
                    .w(sidebar_width)
                    .h_full()
                    .px(px(SIDEBAR_CONTENT_MARGIN))
                    .flex_shrink_0()
                    .overflow_x_hidden()
                    .when_some(brand_strip_bg, |el, color| el.bg(color))
                    .when(sidebar_transparency, |el| {
                        el.border_r_1().border_color(if !is_light {
                            rgba(0xff_ff_ff_1c)
                        } else {
                            rgba(0x1c_26_30_18)
                        })
                    })
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("header-sidebar-toggle")
                            .w_full()
                            .h(px(SIDEBAR_ITEM_HEIGHT))
                            .rounded(px(SIDEBAR_ITEM_RADIUS))
                            .border_1()
                            .border_color(rgba(0x00_00_00_00))
                            .pl(px((SIDEBAR_BRAND_ICON_LEFT - 1.0).max(0.0)))
                            .gap(px(SIDEBAR_BRAND_LABEL_GAP))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .occlude()
                            .overflow_x_hidden()
                            .hover(move |el| meliora_ui_core::glass::droplet_hover(el, chrome_dark))
                            .active(move |el| meliora_ui_core::glass::droplet_active(el, chrome_dark))
                            .tooltip(build_tooltip(toggle_tip))
                            .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                            .on_click(move |_, _, cx| {
                                sidebar_collapsed_entity.update(cx, |v, cx| {
                                    *v = !*v;
                                    cx.notify();
                                });
                            })
                            .child(
                                icon(LISTENFREE_SIDEBAR)
                                    .size(px(SIDEBAR_BRAND_ICON_SIZE))
                                    .flex_shrink_0()
                                    .text_color(theme.text),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(theme.text)
                                    .italic()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(19.0))
                                    .opacity(visuals.label_opacity)
                                    .whitespace_nowrap()
                                    .child("FreeListen"),
                            ),
                    ),
            );
        }

        // macOS reserves the top-left corner for native traffic lights.
        #[cfg(target_os = "macos")]
        {
            bar = bar.child(div().w(px(MACOS_TRAFFIC_LIGHT_SPACER)).flex_shrink_0());
        }

        let mut right_cluster = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(HEADER_RIGHT_GAP))
            .child(self.scan_status.clone())
            .when(show_download,|d|{
                #[cfg(feature="online_sources")]
                {
                    let selected=super::downloads::drawer_open(cx);
                    d.child(header_round_button("topDownloadButton",LISTENFREE_DOWNLOAD,
                        if self.settings.read(cx).interface.language.starts_with("zh"){"下载管理".into()}else{"Downloads".into()},true,&theme)
                        .when(selected,|b|b.bg(theme.nav_button_active).border_color(meliora_ui_core::glass::rim_border(chrome_dark)))
                        .on_click(|_,_,cx|super::downloads::toggle_drawer(cx)))
                }
                #[cfg(not(feature="online_sources"))]
                {d}
            })
            .child(theme_button)
            .child(settings_button);

        #[cfg(not(target_os = "macos"))]
        {
            right_cluster = right_cluster.child(traffic_cluster(window, cx));
        }

        let playback_info = cx.global::<PlaybackInfo>();
        let playback_state = *playback_info.playback_state.read(cx);
        let top_bar_lyric = if !mosaic
            && matches!(playback_state, PlaybackState::Playing | PlaybackState::Paused)
        {
            let text = playback_info.current_lyric_line.read(cx).clone();
            (!text.is_empty()).then_some(text)
        } else {
            None
        };

        // AppShell.qml:1059 & 1127: back button at x=20 (32px) + 8px gap -> search at x=60;
        // right cluster concentric right margin = 32 - 11 - 4 = 17px (`AppShell.qml:1085`).
        let top_content = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .pl(px(20.0))
            .pr(px(17.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(nav_buttons())
            .child(
                {
                use meliora_ui_core::glass::{self, Material};
                // Keep search capsule & dropdown polarity consistent with the
                // surrounding top bar / canvas contrast (no light-flash on dark
                // artwork, and high-opacity frosted backdrop so underlying page
                // text never bleeds through or overlaps search text/suggestions).
                let dark = chrome_dark;
                let idle_dark = chrome_dark;
                let base_text: Rgba = if dark { rgb(0xf4f7fc).into() } else { rgb(0x1b222a).into() };
                let base_secondary: Rgba = if dark { rgba(0xd4_df_ee_cc) } else { rgba(0x3a_46_54_cc) };
                let field_idle_bg = if idle_dark {
                    rgba(0x12_18_22_66)
                } else {
                    rgba(0xff_ff_ff_8a)
                };
                let field_focused_bg = if dark {
                    rgba(0x16_1d_28_ee)
                } else {
                    rgba(0xf7_f9_fc_f4)
                };
                let field_idle_border = glass::rim_border(idle_dark);
                let field_focused_border = if dark {
                    rgba(0xffffff_64)
                } else {
                    rgba(0x1c2630_30)
                };
                let divider_color = if dark {
                    rgba(0xffffff_22)
                } else {
                    rgba(0x1c2630_1a)
                };
                let suggestion_hover_bg = if dark { rgba(0xffffff_1f) } else { rgba(0x000000_0f) };
                let suggestion_selected_bg = if dark { rgba(0xffffff_2e) } else { rgba(0x000000_18) };
                #[cfg(feature = "online_sources")]
                let online_scope=crate::ui::search::online_catalog::is_scope(cx)||crate::ui::library::radio_host::is_scope(cx);
                #[cfg(not(feature = "online_sources"))]
                let online_scope=false;
                if settings_open {
                    let focused = settings_filter_focused;
                    div()
                        .id("settings-route-filter")
                        .occlude()
                        .flex()
                        .items_center()
                        .w(px(filter_width))
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .h(px(TOOLBAR_CONTROL_HEIGHT))
                        .px(px(9.0))
                        .gap(px(6.0))
                        .rounded(px(14.0))
                        .backdrop_filter(Material::GlassPill.filters())
                        .shadow(vec![glass::pill_shadow(if focused { dark } else { idle_dark })])
                        .border_1()
                        .bg(if focused { field_focused_bg } else { field_idle_bg })
                        .border_color(if focused { field_focused_border } else { field_idle_border })
                        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                        .when(focused, |d| {
                            d.on_mouse_down_out(|_, window, _| {
                                window.blur();
                            })
                        })
                        .child(
                            icon(SEARCH)
                                .size(ICON_SM)
                                .flex_shrink_0()
                                .text_color(base_secondary),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_xs()
                                .text_color(base_text)
                                .child(self.settings_filter.clone()),
                        )
                        .into_any_element()
                } else if online_scope {
                    #[cfg(feature = "online_sources")]
                    {
                        let expanded = online_focused && self.suggestion_state.visible(cx);
                        let rows = if expanded {
                            self.suggestion_state.rows.clone()
                        } else {
                            Vec::new()
                        };
                        let selected = self.suggestion_state.selected;
                        let target_height = if expanded {
                            8. + rows.len() as f32 * 36.
                        } else {
                            0.
                        };
                        let now = std::time::Instant::now();
                        let reduced = crate::ui::util::reduced_motion_enabled(cx);
                        let spring_ms = crate::ui::util::motion_duration_ms(cx, 160);
                        self.suggestion_state.spring.set_duration_ms(spring_ms);
                        let (extra_height, moving) =
                            self.suggestion_state.spring.sample(now, target_height, reduced);
                        let fade_ms = crate::ui::util::motion_duration_ms(cx, 140).max(1) as f32;
                        let row_alpha = if reduced {
                            1.
                        } else {
                            self.suggestion_state.fade_started.map_or(1., |since| {
                                (now.saturating_duration_since(since).as_secs_f32() * 1000. / fade_ms)
                                    .clamp(0., 1.)
                            })
                        };
                        if moving || (expanded && row_alpha < 1.) {
                            window.request_animation_frame();
                        }
                        let panel_visible = extra_height > 0.25;
                        let active_surface = online_focused || panel_visible;
                        let popup_weak = cx.weak_entity();
                        let mut unified_capsule = div()
                            .id("listenfree-online-search-field")
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .occlude()
                            .rounded(px(14.0))
                            .backdrop_filter(if panel_visible {
                                Material::Popover.filters()
                            } else {
                                Material::GlassPill.filters()
                            })
                            .shadow(vec![if panel_visible {
                                glass::contact_shadow(dark)
                            } else {
                                glass::pill_shadow(idle_dark)
                            }])
                            .bg(if active_surface {
                                field_focused_bg
                            } else {
                                field_idle_bg
                            })
                            .border_1()
                            .border_color(if active_surface {
                                field_focused_border
                            } else {
                                field_idle_border
                            })
                            .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                            .when(online_focused, |d| {
                                d.on_mouse_down_out(|_, window, _| {
                                    window.blur();
                                })
                            })
                            .child(
                                div()
                                    .w_full()
                                    .h(px(TOOLBAR_CONTROL_HEIGHT - 2.0))
                                    .flex_shrink_0()
                                    .px(px(9.))
                                    .gap(px(6.))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .id("listenfree-online-search-submit")
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit_online(None, window, cx);
                                            }))
                                            .child(icon(SEARCH).size(ICON_SM).text_color(base_secondary)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_xs()
                                            .text_color(base_text)
                                            .child(self.online_filter.clone()),
                                    ),
                            );
                        if panel_visible {
                            let mut list = div()
                                .id("listenfree-online-search-suggestions")
                                .role(gpui::Role::ListBox)
                                .w_full()
                                .h(px(extra_height))
                                .overflow_hidden()
                                .px(px(5.))
                                .py(px(4.))
                                .flex()
                                .flex_col()
                                .on_scroll_wheel(|_, _, cx| cx.stop_propagation());
                            for (index, name) in rows.into_iter().enumerate() {
                                let weak = popup_weak.clone();
                                let value = name.clone();
                                list = list.child(
                                    div()
                                        .id(("listenfree-search-suggestion", index))
                                        .role(gpui::Role::ListBoxOption)
                                        .w_full()
                                        .h(px(36.))
                                        .flex_shrink_0()
                                        .opacity(row_alpha)
                                        .rounded(px(9.))
                                        .px(px(9.))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.))
                                        .text_color(base_text)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(suggestion_hover_bg))
                                        .when(selected == Some(index), move |d| {
                                            d.bg(suggestion_selected_bg)
                                        })
                                        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                                        .on_click(move |_, window, cx| {
                                            cx.stop_propagation();
                                            let _ = weak.update(cx, |this, cx| {
                                                if this.suggestion_state.visible(cx)
                                                    && this.suggestion_state.rows.get(index)
                                                        == Some(&value)
                                                {
                                                    this.submit_online(
                                                        Some(value.clone()),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            });
                                        })
                                        .child(div().truncate().w_full().child(name)),
                                );
                            }
                            unified_capsule = unified_capsule
                                .child(
                                    div()
                                        .mx(px(10.))
                                        .h(px(1.))
                                        .flex_shrink_0()
                                        .bg(divider_color),
                                )
                                .child(list);
                        }
                        div()
                            .relative()
                            .w(px(online_width))
                            .min_w(px(0.))
                            .flex_shrink(1.)
                            .h(px(TOOLBAR_CONTROL_HEIGHT))
                            .child(if panel_visible {
                                deferred(unified_capsule).into_any_element()
                            } else {
                                unified_capsule.into_any_element()
                            })
                            .into_any_element()
                    }
                    #[cfg(not(feature = "online_sources"))]
                    { div().into_any_element() }
                } else if library_active {
                    let focused = mosaic_search_focused;
                    let expanded = focused && self.local_suggestions_visible(cx);
                    let rows = if expanded {
                        self.local_suggestion_rows.clone()
                    } else {
                        Vec::new()
                    };
                    let selected = self.local_suggestion_index;
                    let target_height = if expanded {
                        8. + rows.len() as f32 * 36.
                    } else {
                        0.
                    };
                    let now = std::time::Instant::now();
                    let reduced = crate::ui::util::reduced_motion_enabled(cx);
                    let spring_ms = crate::ui::util::motion_duration_ms(cx, 160);
                    self.local_suggestion_spring.set_duration_ms(spring_ms);
                    let (extra_height, moving) =
                        self.local_suggestion_spring.sample(now, target_height, reduced);
                    let fade_ms = crate::ui::util::motion_duration_ms(cx, 140).max(1) as f32;
                    let row_alpha = if reduced {
                        1.
                    } else {
                        self.local_suggestion_fade.map_or(1., |since| {
                            (now.saturating_duration_since(since).as_secs_f32() * 1000. / fade_ms)
                                .clamp(0., 1.)
                        })
                    };
                    if moving || (expanded && row_alpha < 1.) {
                        window.request_animation_frame();
                    }
                    let panel_visible = extra_height > 0.25;
                    let active_surface = focused || panel_visible;
                    let weak = cx.weak_entity();
                    let mut unified_capsule = div()
                        .id("listenfree-library-search-field")
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .occlude()
                        .rounded(px(14.0))
                        .backdrop_filter(if panel_visible {
                            Material::Popover.filters()
                        } else {
                            Material::GlassPill.filters()
                        })
                        .shadow(vec![if panel_visible {
                            glass::contact_shadow(dark)
                        } else {
                            glass::pill_shadow(idle_dark)
                        }])
                        .bg(if active_surface {
                            field_focused_bg
                        } else {
                            field_idle_bg
                        })
                        .border_1()
                        .border_color(if active_surface {
                            field_focused_border
                        } else {
                            field_idle_border
                        })
                        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                        .when(focused, |d| {
                            d.on_mouse_down_out(|_, window, _| {
                                window.blur();
                            })
                        })
                        .child(
                            div()
                                .w_full()
                                .h(px(TOOLBAR_CONTROL_HEIGHT - 2.0))
                                .flex_shrink_0()
                                .px(px(9.))
                                .gap(px(6.))
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .id("listenfree-library-search-submit")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.submit_library_filter(None, window, cx)
                                        }))
                                        .child(icon(SEARCH).size(ICON_SM).text_color(base_secondary)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .text_xs()
                                        .text_color(base_text)
                                        .child(self.album_filter.clone()),
                                ),
                        );
                    if panel_visible {
                        let mut list = div()
                            .id("listenfree-library-search-suggestions")
                            .role(gpui::Role::ListBox)
                            .w_full()
                            .h(px(extra_height))
                            .overflow_hidden()
                            .px(px(5.))
                            .py(px(4.))
                            .flex()
                            .flex_col()
                            .on_scroll_wheel(|_, _, cx| cx.stop_propagation());
                        for (index, name) in rows.into_iter().enumerate() {
                            let weak = weak.clone();
                            let value = name.clone();
                            list = list.child(
                                div()
                                    .id(("listenfree-library-suggestion", index))
                                    .role(gpui::Role::ListBoxOption)
                                    .w_full()
                                    .h(px(36.))
                                    .flex_shrink_0()
                                    .opacity(row_alpha)
                                    .rounded(px(9.))
                                    .px(px(9.))
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .text_color(base_text)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(suggestion_hover_bg))
                                    .when(selected == Some(index), move |d| {
                                        d.bg(suggestion_selected_bg)
                                    })
                                    .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                                    .on_click(move |_, window, cx| {
                                        cx.stop_propagation();
                                        let _ = weak.update(cx, |this, cx| {
                                            if this.local_suggestions_visible(cx)
                                                && this.local_suggestion_rows.get(index)
                                                    == Some(&value)
                                            {
                                                this.submit_library_filter(
                                                    Some(value.clone()),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        });
                                    })
                                    .child(div().truncate().w_full().child(name)),
                            );
                        }
                        unified_capsule = unified_capsule
                            .child(
                                div()
                                    .mx(px(10.))
                                    .h(px(1.))
                                    .flex_shrink_0()
                                    .bg(divider_color),
                            )
                            .child(list);
                    }
                    div()
                        .relative()
                        .w(px(filter_width))
                        .min_w(px(0.))
                        .flex_shrink(1.)
                        .h(px(TOOLBAR_CONTROL_HEIGHT))
                        .child(if panel_visible {
                            deferred(unified_capsule).into_any_element()
                        } else {
                            unified_capsule.into_any_element()
                        })
                        .into_any_element()
                } else if cx.global::<Models>().switcher_model.read(cx).current()
                    == ViewSwitchMessage::MyLists
                {
                    div()
                        .id("my-lists-route-filter")
                        .occlude()
                        .flex()
                        .items_center()
                        .w(px(filter_width))
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .h(px(TOOLBAR_CONTROL_HEIGHT))
                        .px(px(9.0))
                        .gap(px(6.0))
                        .rounded(px(14.0))
                        .backdrop_filter(Material::GlassPill.filters())
                        .shadow(vec![glass::pill_shadow(if my_lists_focused {
                            dark
                        } else {
                            idle_dark
                        })])
                        .border_1()
                        .bg(if my_lists_focused { field_focused_bg } else { field_idle_bg })
                        .border_color(if my_lists_focused { field_focused_border } else { field_idle_border })
                        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
                        .when(my_lists_focused, |d| {
                            d.on_mouse_down_out(|_, window, _| {
                                window.blur();
                            })
                        })
                        .child(
                            div()
                                .id("my-lists-global-search")
                                .cursor_pointer()
                                .flex_shrink_0()
                                .tooltip(build_tooltip(tr!(
                                    "SEARCH_PLACEHOLDER",
                                    "Search songs, artists or lyrics"
                                )))
                                .on_click(move |_, window, cx| {
                                    if mosaic {window.blur();} else {window.dispatch_action(Box::new(Search), cx);}
                                })
                                .child(icon(SEARCH).size(ICON_SM).text_color(base_secondary)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_xs()
                                .text_color(base_text)
                                .child(if mosaic { self.album_filter.clone() } else { self.local_filter.clone() }),
                        )
                        .into_any_element()
                } else {
                    search_bar_sized(
                        cx,
                        search_metrics.search_width,
                        search_metrics.show_shortcut_hint,
                    )
                    .into_any_element()
                }},
            )
            // AppShell.qml:1070-1082: topBarCurrentLyric centered in topBar.
            .child(
                div()
                    .flex_1()
                    .min_w(px(8.0))
                    .px(px(12.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(top_bar_lyric, |d, line| {
                        d.child(
                            div()
                                .id("top-bar-current-lyric")
                                .max_w_full()
                                .truncate()
                                .text_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .opacity(0.86)
                                .child(line),
                        )
                    }),
            )
            .child(right_cluster);

        bar.child(top_content)
    }
}

pub struct ScanStatus {
    scan_model: Entity<ScanEvent>,
}

impl ScanStatus {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let scan_model = cx.global::<Models>().scan_state.clone();

        cx.new(|cx| {
            cx.observe(&scan_model, |_, _, cx| {
                cx.notify();
            })
            .detach();

            Self { scan_model }
        })
    }
}

impl Render for ScanStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let status = self.scan_model.read(cx);
        // AppShell.qml top bar does not show a permanent idle folder icon; only
        // display scan status when an actual library scan or warning is active.
        let active_scan = matches!(
            status,
            ScanEvent::Cleaning
                | ScanEvent::ScanProgress { .. }
                | ScanEvent::WaitingForMissingFolderDecision { .. }
        );
        if !active_scan {
            return div().into_any_element();
        }
        let scan_icon = Some(FOLDER_SEARCH);

        div()
            .id("scan-status")
            .flex()
            .items_center()
            .text_sm()
            .when_some(scan_icon, |this, scan_icon| {
                this.child(
                    div()
                        .mr(px(4.0))
                        .flex()
                        .items_center()
                        .child(icon(scan_icon).size(ICON_SM)),
                )
            })
            .tooltip(build_complex_tooltip(|_, cx| {
                let theme = cx.global::<Theme>();
                div()
                    .max_w(px(350.))
                    .text_color(theme.text)
                    .child(
                        div()
                            .mb(px(2.0))
                            .font_weight(FontWeight::BOLD)
                            .child(tr!("SCAN_WATCHING_TOOLTIP_HEADER", "Watching for changes")),
                    )
                    .child(div().child(tr!(
                        "SCAN_WATCHING_TOOLTIP_BODY",
                        "ListenFree is watching your files for updates and will automatically \
                        update the library when changes are made."
                    )))
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .child(tr!(
                                "SCAN_WATCHING_TOOLTIP_DISABLE_HINT",
                                "You can disable this functionality in the library settings."
                            )),
                    )
            }))
            .text_color(theme.text_secondary)
            .child(match status {
                ScanEvent::ScanCompleteIdle { .. }
                | ScanEvent::ScanCompleteWatching { .. }
                | ScanEvent::TargetedRescanComplete { .. }
                | ScanEvent::Cleaning
                | ScanEvent::PlaylistsUpdated(_) | ScanEvent::MaintenanceChanged(_) => SharedString::from(""),
                ScanEvent::ScanProgress { current, total } => {
                    if *total == u64::MAX {
                        let quantized = current / 100 * 100;
                        tr!(
                            "SCAN_PROGRESS_DISCOVERING",
                            "Scanning {{current}} files...",
                            current = quantized
                        )
                        .into()
                    } else {
                        tr!(
                            "SCAN_PROGRESS_SCANNING",
                            "Scanning {{percentage}}%",
                            percentage = (*current as f64 / *total as f64 * 100.0).round()
                        )
                        .into()
                    }
                }
                ScanEvent::WaitingForMissingFolderDecision { .. } => {
                    tr!("SCANNING_MISSING_DIALOG_TITLE").into()
                }
            })
            .into_any_element()
    }
}

fn search_bar_sized(cx: &App, width: f32, show_shortcut_hint: bool) -> impl IntoElement {
    use meliora_ui_core::{
        canvas_background as canvas,
        glass::{self, Material},
    };
    let projected = canvas::active(cx);
    let theme = if projected {
        canvas::glass_theme(cx)
    } else {
        cx.global::<Theme>()
    };
    let dark = {
        let bg = theme.background_primary;
        if bg.alpha == 0.0 {
            0.2126 * theme.text.red + 0.7152 * theme.text.green + 0.0722 * theme.text.blue > 0.5
        } else {
            0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
        }
    };
    let hint = show_shortcut_hint
        .then(|| super::settings::shortcut_host::search_hint(cx))
        .flatten();
    let idle = if dark {
        rgba(0x12_18_22_66)
    } else {
        rgba(0xff_ff_ff_8a)
    };
    let border = glass::rim_border(dark);
    let hover = if dark {
        rgba(0x18_20_2c_88)
    } else {
        rgba(0xff_ff_ff_b4)
    };
    let hover_border = if dark {
        rgba(0xffffff_64)
    } else {
        rgba(0x1c2630_30)
    };
    let hint_bg = if dark {
        rgba(0xffffff_1c)
    } else {
        rgba(0x000000_0e)
    };
    let placeholder_text = if dark {
        rgba(0xe8_ef_f8_cc)
    } else {
        rgba(0x28_32_3e_cc)
    };

    div()
        .id("search-bar")
        .occlude()
        .flex()
        .items_center()
        .justify_between()
        .flex_shrink(1.0)
        .w(px(width))
        .min_w(px(0.0))
        .h(px(TOOLBAR_CONTROL_HEIGHT))
        .px(px(12.0))
        .rounded(px(14.0))
        .backdrop_filter(Material::GlassPill.filters())
        .shadow(vec![glass::pill_shadow(dark)])
        .border_1()
        .border_color(border)
        .bg(idle)
        .cursor(CursorStyle::PointingHand)
        .hover(move |style: StyleRefinement| style.bg(hover).border_color(hover_border))
        .on_mouse_down(MouseButton::Left, swallow_titlebar_drag)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(Search), cx);
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap(px(8.0))
                .child(
                    icon(SEARCH)
                        .size(ICON_SM)
                        .flex_shrink_0()
                        .text_color(placeholder_text),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_xs()
                        .text_color(placeholder_text)
                        .child(fallback_search_placeholder(cx)),
                ),
        )
        .when_some(hint, |this,hint| {
            this.child(
                div()
                    .flex_shrink_0()
                    .ml(px(6.0))
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded_sm()
                    .border_1()
                    .border_color(border)
                    .bg(hint_bg)
                    .text_color(theme.text_secondary)
                    .text_size(px(10.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(hint),
            )
        })
}

/// 顶栏搜索框：保留现有公开签名，点击后打开搜索调色板。
pub fn search_bar(cx: &App) -> impl IntoElement {
    search_bar_sized(cx, 260.0, true)
}
