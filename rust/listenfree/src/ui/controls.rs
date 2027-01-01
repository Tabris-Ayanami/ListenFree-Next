mod info_section;
mod glass_light;
mod island_motion;
mod round_button_motion;
pub(crate) mod disc_motion;
mod listenfree_island_geometry;
mod replaygain;
pub(crate) mod original_mode_button;

pub use info_section::InfoSection;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use crate::ui::{
    components::{
        context::context,
        icons::{
            DOTS_VERTICAL, LISTENFREE_CHEVRON_LEFT, LISTENFREE_CHEVRON_RIGHT, LISTENFREE_HEART,
            LISTENFREE_HEART_FILLED, LISTENFREE_NEXT, LISTENFREE_PAUSE, LISTENFREE_PLAY,
            LISTENFREE_PREVIOUS,
            LISTENFREE_QUEUE, LISTENFREE_VOLUME_0, LISTENFREE_VOLUME_1, LISTENFREE_VOLUME_2,
            LYRICS, MAXIMIZE, MICROPHONE, icon,
        },
        menu::{menu, menu_check_item},
        modal::ModalActive,
        popover::ClosePopover,
        slider::{SLIDER_CHANGE_INTERVAL, slider},
        tooltip::{build_tooltip, tooltip_container},
    },
    global_actions::{Next, PlayPause, Previous, StopAfterCurrent},
    models::{Models, POSITION_DISPLAY_QUANTUM_MS, PlaybackInfo},
    theme::Theme,
    util::{CachedTimeText, format_duration, seek_to_fraction, volume_toggle_target},
};
use cntp_i18n::tr;
use gpui::{InteractiveElement, prelude::FluentBuilder, *};
use meliora_playback::{interface::PlaybackInterface, thread::PlaybackState};
use meliora_settings::{SettingsGlobal, replaygain::ReplayGainMode};

use self::listenfree_island_geometry::{
    IslandCollapsedGeometry, IslandExpandedGeometry, IslandExtrasPlacement, IslandExtrasPolicy, Rect as IslandRect, compute_collapsed_geometry,
    compute_expanded_geometry,
};
use self::replaygain::ReplayGainButton;
use self::island_motion::{Curve, MotionValue};
use self::round_button_motion::{RoundButton,RoundStyle};
use super::now_playing_morph::{Frame as MorphFrame, Source as MorphSource};

const VOLUME_ECHO_GRACE: Duration = Duration::from_millis(600);
const VOLUME_ECHO_EPSILON: f32 = 0.005;
const VOLUME_WHEEL_STEP: f64 = 0.04;
/// Optical material parameters, in logical pixels. The GPU captures the current
/// prior scene and composites refraction before drawing sharp buttons and text.
pub(super) fn island_glass_filters() -> Vec<Filter> {
    island_glass_filters_with_light(Filter::DEFAULT_GLASS_LIGHT_X)
}
pub(super) fn island_glass_filters_with_light(light_x: f32) -> Vec<Filter> {
    vec![Filter::LiquidGlass {
        // Crystalline Liquid Glass lens: tight clear diffusion, deep bevel edge,
        // pronounced Snell refraction thickness, and vivid Fresnel light catch.
        blur: px(3.8),
        edge: px(16.0),
        thickness: px(28.0),
        reflection: 0.94,
        light_x,
    }]
}

pub(super) fn island_tint(theme: &Theme) -> Rgba {
    let base = theme.background_secondary;
    let dark = 0.2126 * base.red + 0.7152 * base.green + 0.0722 * base.blue < 0.5;
    // Translucent crystal white glass in Light mode and smoked obsidian glass
    // in Dark mode so Snell refraction & chromatic rim stay vividly visible.
    if dark {
        Rgba::new(0.08, 0.10, 0.14, 0.34)
    } else {
        Rgba::new(1.0, 1.0, 1.0, 0.38)
    }
}

fn island_is_dark(theme: &Theme) -> bool {
    let base = theme.background_secondary;
    0.2126 * base.red + 0.7152 * base.green + 0.0722 * base.blue < 0.5
}

/// Crisp 3D optical glass rim + top/bottom meniscus specular sheen that gives
/// the floating island convex liquid-glass volume without muddying transparency.
fn island_glass_rim_overlay(radius: f32, dark: bool) -> impl IntoElement {
    let border_col = if dark {
        rgba(0xffffff_58)
    } else {
        rgba(0xffffff_e2)
    };
    let top_glint = if dark {
        Rgba::new(1.0, 1.0, 1.0, 0.14)
    } else {
        Rgba::new(1.0, 1.0, 1.0, 0.30)
    };
    let bottom_bounce = if dark {
        Rgba::new(1.0, 1.0, 1.0, 0.05)
    } else {
        Rgba::new(1.0, 1.0, 1.0, 0.16)
    };
    let clear = Rgba::new(1.0, 1.0, 1.0, 0.0);
    // GPUI overflow masks are rectangular. Both gradient quads need their
    // own concentric inner radius, inset by the 1 px rim on all four sides.
    let highlight = || div().absolute().inset_0().rounded(px((radius - 1.0).max(0.0)));
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .border_1()
        .border_color(border_col)
        .child(
            highlight().bg(linear_gradient(
                180.0,
                linear_color_stop(top_glint, 0.0),
                linear_color_stop(clear, 0.42),
            )),
        )
        .child(
            highlight().bg(linear_gradient(
                0.0,
                linear_color_stop(bottom_bounce, 0.0),
                linear_color_stop(clear, 0.20),
            )),
        )
}

pub(crate) fn expanded_dock_height() -> Pixels {
    px(listenfree_island_geometry::HEIGHT_EXPANDED
        + listenfree_island_geometry::EDGE_MARGIN
        + 2.0)
}

fn optical_contact_shadow() -> Vec<BoxShadow> {
    // GPUI paints box shadow before capture, so keep negative spread and
    // downward offset to lift the floating island cleanly without darkening glass.
    vec![BoxShadow::new(px(0.0), px(6.0), hsla(0.0, 0.0, 0.0, 0.11))
        .blur_radius(px(12.0))
        .spread_radius(px(-3.0))]
}

/// Maps volume in `[0.0, 1.0]` to ListenFree's `volume0`/`volume1`/`volume2` SVGs,
/// matching `FloatingPlayer.qml` (`volumeValue <= 0 ? 0 : Math.max(1, Math.round(volumeValue * 3))`)
/// clamped by `IconGlyph.qml` (`Math.min(2, Math.max(0, volumeLevel))`).
fn listenfree_volume_icon(volume: f64) -> &'static str {
    if !volume.is_finite() || volume <= 0.0 {
        LISTENFREE_VOLUME_0
    } else if volume >= 0.5 {
        LISTENFREE_VOLUME_2
    } else {
        LISTENFREE_VOLUME_1
    }
}

fn normalized_vertical_volume(y: f32, top_y: f32, height: f32) -> f32 {
    if !y.is_finite() || !top_y.is_finite() || !height.is_finite() || height <= 0.0 {
        return 0.0;
    }
    (1.0 - (y - top_y) / height).clamp(0.0, 1.0)
}

// FloatingPlayer.adjustVolume consumes one signed step per event. GPUI
// reports lines for a wheel and pixels for a touchpad, with different scales.
fn wheel_volume_delta(vertical: f32) -> f64 {
    if !vertical.is_finite() || vertical == 0.0 {
        return 0.0;
    }
    f64::from(vertical.signum()) * VOLUME_WHEEL_STEP
}

const VOLUME_PIXEL_STEP_PX: f32 = 24.0;

fn volume_wheel_delta_from_scroll(delta: ScrollDelta, wheel_debt: &mut f32) -> f64 {
    match delta {
        ScrollDelta::Lines(lines) => {
            *wheel_debt = 0.0;
            wheel_volume_delta(lines.y)
        }
        ScrollDelta::Pixels(pixels) => {
            let py = f32::from(pixels.y);
            if !py.is_finite() || py.abs() < 0.01 {
                return 0.0;
            }
            *wheel_debt += py / VOLUME_PIXEL_STEP_PX;
            let steps = wheel_debt.trunc();
            if steps == 0.0 {
                return 0.0;
            }
            *wheel_debt -= steps;
            (f64::from(steps) * VOLUME_WHEEL_STEP).clamp(-1.0, 1.0)
        }
    }
}

fn scroll_volume(
    controls: &WeakEntity<SecondaryControls>,
    event: &ScrollWheelEvent,
    cx: &mut App,
) {
    // The deferred capsule and the button can be under the same pointer.
    cx.stop_propagation();
    let _ = controls.update(cx, |this, cx| this.handle_volume_wheel(event.delta, cx));
}

const VOLUME_ESCAPE_BLOCKED_CONTEXTS: &[&str] = &[
    "SettingsWindow",
    "EqualizerView",
    "Immersive",
    "Dropdown",
    "TextInput",
];

fn is_plain_escape_key(key: &str, has_modifiers: bool) -> bool {
    !has_modifiers && key == "escape"
}

fn should_dismiss_volume_on_observed_escape(
    key: &str,
    has_modifiers: bool,
    action_resolved: bool,
    blocked_context: bool,
) -> bool {
    is_plain_escape_key(key, has_modifiers) && !action_resolved && !blocked_context
}

fn can_dismiss_volume_capsule(
    same_window: bool,
    volume_visible: bool,
    collapsed: bool,
    immersive_active: bool,
    modal_active: bool,
) -> bool {
    same_window && volume_visible && !collapsed && !immersive_active && !modal_active
}

/// `entity` 变化时重新渲染；这是那些自身不带额外状态的全局模型镜像的默认接线。
pub(crate) fn observe_notify<O: 'static, T: 'static>(cx: &mut Context<O>, entity: &Entity<T>) {
    cx.observe(entity, |_, _, cx| {
        cx.notify();
    })
    .detach();
}

/// 走带按钮共用的按下处理：阻止冒泡并抑制默认处理，把动作留给点击处理器。
fn swallow_press(_: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    window.prevent_default();
}

/// 播放/暂停按钮文案；保持 `PAUSE` / `PLAY` 的单一定义。
fn play_pause_tooltip(is_playing: bool) -> SharedString {
    if is_playing {
        tr!("PAUSE", "Pause").into()
    } else {
        tr!("PLAY", "Play").into()
    }
}

/// 静音/取消静音按钮文案；保持 `UNMUTE` / `MUTE` 的单一定义。
fn volume_mute_tooltip(is_muted: bool) -> SharedString {
    if is_muted {
        tr!("UNMUTE", "Unmute").into()
    } else {
        tr!("MUTE", "Mute").into()
    }
}

/// 上/下一曲按钮各自派发哪种走带动作。
#[derive(Clone, Copy)]
enum TransportAction {
    Previous,
    Next,
}

impl TransportAction {
    fn dispatch(self, window: &mut Window, cx: &mut App) {
        match self {
            TransportAction::Previous => window.dispatch_action(Box::new(Previous), cx),
            TransportAction::Next => window.dispatch_action(Box::new(Next), cx),
        }
    }
}

/// 浮岛圆形图标按钮（ListenFree 风格）：上/下一首及尾部 5 键统一采用圆形轻抬起按钮外观。
fn transport_button(
    id: &'static str,
    icon_path: &'static str,
    tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    action: TransportAction,
    button_size: f32,
    glyph_size: f32,
    theme: &Theme,
) -> RoundButton {
    RoundButton::new(id,button_size,glyph_size,icon_path,theme.text,true,RoundStyle::raised(theme,false))
        .on_mouse_down(MouseButton::Left,swallow_press)
        .on_click(move|_,window,cx|action.dispatch(window,cx))
        .tooltip(tooltip)
}

fn island_round_button(
    id:&'static str,diameter:f32,glyph_size:f32,path:&'static str,color:Rgba,enabled:bool,theme:&Theme,
)->RoundButton{
    RoundButton::new(id,diameter,glyph_size,path,color,enabled,RoundStyle::raised(theme,false))
        .on_mouse_down(MouseButton::Left,swallow_press)
}
fn prominent_round_button(id:&'static str,diameter:f32,glyph_size:f32,playing:bool,theme:&Theme)->RoundButton{
    RoundButton::new(id,diameter,glyph_size,if playing{LISTENFREE_PAUSE}else{LISTENFREE_PLAY},
        theme.button_primary_text,true,RoundStyle::raised(theme,true))
        .on_mouse_down(MouseButton::Left,swallow_press)
        .on_click(|_,window,cx|window.dispatch_action(Box::new(PlayPause),cx))
        .tooltip(build_tooltip(play_pause_tooltip(playing)))
}

/// 播放栏 25×25 方形开关（ReplayGain 等共用外观）；保留签名以兼容 `replaygain.rs`。
fn playback_toggle_button<D>(button: D, theme: &Theme) -> D
where
    D: Styled + StatefulInteractiveElement,
{
    button
        .rounded(px(theme.radius_sm))
        .w(px(25.0))
        .h(px(25.0))
        .mt(px(2.0))
        .flex()
        .items_center()
        .justify_center()
        .border_color(theme.playback_button_border)
        .bg(theme.playback_button)
        .cursor_pointer()
        .hover(|this| this.bg(theme.playback_button_hover))
        .active(|this| this.bg(theme.playback_button_active))
}

fn compact_extra_button<D>(button: D, theme: &Theme) -> D
where
    D: Styled + StatefulInteractiveElement,
{
    button
        .rounded(px(theme.radius_sm))
        .size(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .border_color(theme.playback_button_border)
        .bg(theme.playback_button)
        .cursor_pointer()
        .hover(|this| this.bg(theme.playback_button_hover))
        .active(|this| this.bg(theme.playback_button_active))
}

pub struct Controls {
    info_section: Entity<InfoSection>,
    playback_section: Entity<PlaybackSection>,
    scrubber: Entity<Scrubber>,
    secondary_controls: Entity<SecondaryControls>,
    extras_controls: Entity<ExtrasControls>,
    collapsed: Entity<bool>,
    surface_motion: MotionValue,
    disc_motion: disc_motion::DiscMotion,
    detail_handoff_angle: Option<f32>,
    cover_motion: MotionValue,
    island_content_motion: MotionValue,
    glass_light: glass_light::GlassLight,
    detail_in_transition: bool,
    last_morph_source: Rc<Cell<Option<MorphSource>>>,
    last_dock_frame: Rc<Cell<Option<MorphFrame>>>,
    playback_info: PlaybackInfo,
    #[allow(dead_code)]
    left_width: Entity<Pixels>,
    #[allow(dead_code)]
    right_width: Entity<Pixels>,
}

fn island_frame(
    geom: IslandExpandedGeometry,
    shape_t: f32,
    cover_t: f32,
) -> IslandCollapsedGeometry {
    let collapsed = compute_collapsed_geometry();
    let lerp = |a: f32, b: f32, t: f32| a + (b-a)*t;
    let rect = |a: IslandRect, b: IslandRect, t: f32| IslandRect::new(
        lerp(a.x,b.x,t),lerp(a.y,b.y,t),lerp(a.width,b.width,t),lerp(a.height,b.height,t));
    let expanded_play = IslandRect::new(
        geom.transport.x +(geom.transport.width-geom.button_size)*0.5,
        geom.transport.y, geom.button_size, geom.button_size);
    let expanded_toggle = IslandRect::new(
        geom.right_group.x+geom.right_group.width-geom.button_size,
        geom.right_group.y,geom.button_size,geom.button_size);
    IslandCollapsedGeometry {
        edge_margin: geom.edge_margin,
        width: lerp(geom.island_width, collapsed.width, shape_t),
        height: lerp(geom.island_height, collapsed.height, shape_t),
        corner_radius: lerp(geom.corner_radius, collapsed.corner_radius, shape_t),
        cover: rect(geom.cover,collapsed.cover,cover_t),
        cover_corner_radius: lerp(geom.cover_corner_radius,collapsed.cover_corner_radius,cover_t),
        play_pause: rect(expanded_play,collapsed.play_pause,shape_t),
        play_pause_glyph_size: lerp(geom.button_glyph_size,collapsed.play_pause_glyph_size,shape_t),
        expand: rect(expanded_toggle,collapsed.expand,shape_t),
        expand_glyph_size: lerp(geom.button_glyph_size,collapsed.expand_glyph_size,shape_t),
    }
}

// AppShell.qml binds the shared surface and artwork to the moving island.
// The normal island stops rendering once it fades out. Copy its two clocks
// at handoff so a quick reverse or a later close still lands on the live dock.
#[derive(Clone, Copy)]
pub(super) struct DetailAnchor {
    source: MorphSource,
    shape: MotionValue,
    cover: MotionValue,
    shape_curve: Curve,
}

impl DetailAnchor {
    pub(super) fn sample(mut self, now: Instant, width: f32, height: f32) -> MorphSource {
        if !self.shape.moving() && !self.cover.moving() {
            return self.source.resized(width, height);
        }

        let mut source = self.source;
        let geometry = |w| compute_expanded_geometry(w, IslandExtrasPolicy::None);
        let before = island_frame(geometry(source.viewport.0), self.shape.current(), self.cover.current());
        let after = island_frame(
            geometry(width),
            self.shape.advance(now, self.shape_curve),
            self.cover.advance(now, Curve::CubicInOut),
        );

        // Apply deltas to the measured frame, preserving the original border
        // and bottom inset at fractional DPI. Width follows only the expanded
        // share of the shell when the viewport changes during a collapse.
        let dy = (height - source.viewport.1) - (after.height - before.height);
        source.surface.y += dy;
        source.surface.w += after.width - before.width;
        source.surface.h += after.height - before.height;
        source.surface.radius = after.corner_radius;
        source.dock_frame.y += dy;
        source.dock_frame.w = (source.dock_frame.w + (width - source.viewport.0)).max(1.0);
        source.dock_frame.h = (source.dock_frame.h + (after.height - before.height)).max(1.0);
        source.cover.x += after.cover.x - before.cover.x;
        source.cover.y += dy + (after.cover.y - before.cover.y);
        source.cover.w = after.cover.width;
        source.cover.h = after.cover.height;
        source.cover.radius = after.cover_corner_radius;
        source.viewport = (width, height);
        source
    }
}

impl Controls {
    pub fn new(cx: &mut App, show_queue: Entity<bool>, show_lyrics: Entity<bool>) -> Entity<Self> {
        let models = cx.global::<Models>();
        let left_width = models.controls_left_width.clone();
        let right_width = models.controls_right_width.clone();
        let settings_open = models.settings_open.clone();
        let info_section = InfoSection::new(cx);
        let playback_section = PlaybackSection::new(cx);
        let scrubber = Scrubber::new(cx);
        let collapsed = cx.new(|_| false);
        let secondary_controls = SecondaryControls::new_with_controls(
            cx,
            show_queue.clone(),
            show_lyrics.clone(),
            info_section.clone(),
            collapsed.clone(),
        );
        let extras_controls = ExtrasControls::new(cx, show_queue, show_lyrics);
        let playback_info = cx.global::<PlaybackInfo>().clone();

        cx.new(|cx| {
            observe_notify(cx, &collapsed);
            observe_notify(cx, &settings_open);
            observe_notify(cx, &info_section);
            observe_notify(cx, &playback_info.playback_state);
            observe_notify(cx, &playback_info.stop_after_current);
            cx.observe(&playback_info.current_track, |this: &mut Self, _, cx| {
                this.detail_handoff_angle = None;
                this.disc_motion.reset();
                cx.notify();
            }).detach();

            Self {
                info_section,
                playback_section,
                scrubber,
                secondary_controls,
                extras_controls,
                collapsed,
                surface_motion: MotionValue::new(false),
                disc_motion: disc_motion::DiscMotion::default(),
                detail_handoff_angle: None,
                cover_motion: MotionValue::new(false),
                island_content_motion: MotionValue::new(false),
                glass_light: glass_light::GlassLight::new(),
                detail_in_transition: false,
                last_morph_source: Rc::new(Cell::new(None)),
                last_dock_frame: Rc::new(Cell::new(None)),
                playback_info,
                left_width,
                right_width,
            }
        })
    }

    pub(crate) fn dismiss_volume_capsule_for_window(
        &mut self,
        window_id: WindowId,
        cx: &mut Context<Self>,
    ) -> bool {
        if *self.collapsed.read(cx) || *cx.global::<Models>().settings_open.read(cx) {
            return false;
        }
        self.secondary_controls.update(cx, |secondary, cx| {
            secondary.dismiss_volume_capsule_for_window(window_id, cx)
        })
    }

    pub(crate) fn collapsed_state(&self) -> Entity<bool> {
        self.collapsed.clone()
    }

    pub(crate) fn dock_height(&self, cx: &App) -> Pixels {
        px(if *self.collapsed.read(cx) || *cx.global::<Models>().settings_open.read(cx) {
            listenfree_island_geometry::HEIGHT_COLLAPSED
        } else {
            listenfree_island_geometry::HEIGHT_EXPANDED
        } + listenfree_island_geometry::EDGE_MARGIN + 2.0)
    }

    pub(crate) fn current_dock_height(&self, cx: &App) -> Pixels {
        if self.surface_motion.moving() {
            let t = self.surface_motion.current().clamp(0.0, 1.0);
            let h = listenfree_island_geometry::HEIGHT_EXPANDED
                + (listenfree_island_geometry::HEIGHT_COLLAPSED
                    - listenfree_island_geometry::HEIGHT_EXPANDED)
                    * t;
            px(h + listenfree_island_geometry::EDGE_MARGIN + 2.0)
        } else {
            self.dock_height(cx)
        }
    }

    pub(super) fn cover_angle(&self) -> f32 {
        self.detail_handoff_angle.unwrap_or_else(|| self.disc_motion.angle())
    }

    pub(super) fn accept_detail_angle(&mut self, angle: f32, cx: &mut Context<Self>) {
        self.detail_handoff_angle = Some(angle);
        self.disc_motion.set_angle(angle);
        cx.notify();
    }

    pub(super) fn set_detail_transition(&mut self, value: bool, cx: &mut Context<Self>) {
        if self.detail_in_transition != value {
            self.detail_in_transition = value;
            if value { self.disc_motion.reset(); self.glass_light.reset(); }
            cx.notify();
        }
    }

    pub(super) fn detail_anchor(&self, w: f32, h: f32, cx: &App) -> DetailAnchor {
        // Preserve the viewport measured by the probe. A resize may already
        // be pending on the first frame of the detail transition.
        let (w, h) = self.last_morph_source.get().map_or((w, h), |source| source.viewport);
        DetailAnchor {
            source: self.morph_source(w, h, cx),
            shape: self.surface_motion,
            cover: self.cover_motion,
            shape_curve: if crate::ui::util::bright_motion_style(cx) {
                Curve::Island
            } else {
                Curve::IslandElegant
            },
        }
    }

    fn morph_source(&self, w: f32, h: f32, cx: &App) -> MorphSource {
        if let Some(mut source) = self.last_morph_source.get() {
            source.light_x = self.glass_light.value();
            source.light_started = Instant::now();
            return source.resized(w,h);
        }
        let collapsed = *self.collapsed.read(cx) || *cx.global::<Models>().settings_open.read(cx);
        let wide = compute_expanded_geometry(w, IslandExtrasPolicy::None);
        let pill = compute_collapsed_geometry();
        let (edge,sw,sh,r,c,cr)=if collapsed {
            (pill.edge_margin,pill.width,pill.height,pill.corner_radius,pill.cover,pill.cover_corner_radius)
        } else {
            (wide.edge_margin,wide.island_width,wide.island_height,wide.corner_radius,wide.cover,wide.cover_corner_radius)
        };
        let y=h-sh-edge;
        MorphSource{surface:MorphFrame::new(edge,y,sw,sh,r),
            cover:MorphFrame::new(edge+c.x,y+c.y,c.width,c.height,cr),
            dock_frame:MorphFrame::new(0.0,y-2.0,w,sh+edge+2.0,0.0),
            edge_margin:edge,viewport:(w,h),expanded:!collapsed,
            light_x:self.glass_light.value(),light_started:Instant::now()}
    }

    fn dock_frame_probe(&self) -> impl IntoElement {
        let saved = self.last_dock_frame.clone();
        canvas(|_, _, _| (), move |bounds, _, _, _| {
            saved.set(Some(MorphFrame::new(
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
                0.0,
            )));
        })
        .absolute()
        .inset_0()
    }

    fn morph_source_probe(&self, radius: f32, cover: IslandRect, cover_radius: f32, edge: f32, expanded: bool) -> impl IntoElement {
        let saved = self.last_morph_source.clone();
        let saved_dock = self.last_dock_frame.clone();
        let light_x = self.glass_light.value();
        canvas(|_,_,_| (), move |bounds,_,window,_| {
            let (x,y,w,h)=(bounds.origin.x.as_f32(),bounds.origin.y.as_f32(),bounds.size.width.as_f32(),bounds.size.height.as_f32());
            let vp=window.viewport_size();
            let (vw, vh) = (vp.width.as_f32(), vp.height.as_f32());
            let dock_frame = saved_dock.get().unwrap_or_else(|| {
                let dock_x = x - edge;
                MorphFrame::new(
                    dock_x,
                    y - 2.0,
                    (vw - dock_x.max(0.0) * 2.0).max(w + edge * 2.0),
                    h + edge + 2.0,
                    0.0,
                )
            });
            saved.set(Some(MorphSource {
                surface:MorphFrame::new(x,y,w,h,radius),
                cover:MorphFrame::new(x+cover.x,y+cover.y,cover.width,cover.height,cover_radius),
                dock_frame,
                viewport:(vw,vh),expanded,edge_margin:edge,
                light_x,light_started:Instant::now(),
            }));
        }).absolute().inset_0()
    }

    fn on_glass_pointer(&mut self, event: &gpui::MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.detail_in_transition || crate::ui::util::reduced_motion_enabled(cx) { return; }
        let viewport = window.viewport_size();
        let surface = self.morph_source(viewport.width.as_f32(), viewport.height.as_f32(), cx).surface;
        let x = event.position.x.as_f32();
        let y = event.position.y.as_f32();
        if x < surface.x || x > surface.x + surface.w || y < surface.y || y > surface.y + surface.h {
            return;
        }
        let fraction = (x - surface.x) / surface.w.max(1.0);
        if self.glass_light.point(fraction, Instant::now()) { cx.notify(); }
    }

    fn on_glass_hover(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if !*hovered && self.glass_light.leave(Instant::now()) { cx.notify(); }
    }

    pub(super) fn artwork_snapshot(&self,cx:&App)->meliora_ui_core::components::managed_image::CurrentArtwork {
        self.info_section.read(cx).artwork_snapshot()
    }
    pub(super) fn morph_cover(&self, frame:MorphFrame,right_fade:f32,live_frame:Option<std::sync::Arc<gpui::RenderImage>>,angle:Option<f32>,cx:&App)->AnyElement {
        self.info_section.read(cx).render_morph_cover(frame.w,frame.h,frame.radius,right_fade,live_frame,angle,cx)
    }

    fn render_collapsed_pill(
        &self,
        pill: IslandCollapsedGeometry,
        transition: Option<(IslandExpandedGeometry, f32)>,
        target_collapsed: bool,
        disc:Option<(f32,bool)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let state = *self.playback_info.playback_state.read(cx);
        let stop_after_current = *self.playback_info.stop_after_current.read(cx);
        let collapsed = self.collapsed.clone();

        let cover = self.info_section.read(cx).render_cover_slot(
            self.info_section.downgrade(),
            pill.cover.width,
            pill.cover_corner_radius,
            true,
            disc,
            cx,
        );

        let play_pause = context("collapsed-play-button-context")
            .with(
                prominent_round_button("collapsed-play-button",pill.play_pause.width,
                    pill.play_pause_glyph_size,state==PlaybackState::Playing,theme),
            )
            .child(menu().item(menu_check_item(
                "collapsed-stop-after-current-menu-item",
                stop_after_current,
                tr!("ACTION_STOP_AFTER_CURRENT"),
                |_, window, cx| {
                    window.dispatch_action(Box::new(StopAfterCurrent), cx);
                },
            )));

        // QML chevronDown rotated −90° about (12,12). Use the identical original
        // static right SVG; upstream observed DirectX runtime-transform displacement.
        let expand_button =
            island_round_button("floating-expand-button",pill.expand.width,pill.expand_glyph_size,
                if target_collapsed{LISTENFREE_CHEVRON_RIGHT}else{LISTENFREE_CHEVRON_LEFT},theme.text,true,theme)
                .tooltip(build_tooltip(if target_collapsed { tr!("EXPAND_PLAYER", "Expand Player") } else { tr!("COLLAPSE_PLAYER", "Collapse Player") }))
                .on_click(move |_, _, cx| {
                    if *cx.global::<Models>().settings_open.read(cx) {
                        crate::ui::settings::close_settings(cx);
                        collapsed.update(cx, |v, cx| {
                            *v = false;
                            cx.notify();
                        });
                    } else {
                        collapsed.update(cx, |v, cx| {
                            *v = !*v;
                            cx.notify();
                        });
                    }
                });

        div()
            .relative()
            .w_full()
            .px(px(pill.edge_margin))
            .pt(px(2.0))
            .pb(px(pill.edge_margin))
            .flex()
            .items_center()
            .when(!self.detail_in_transition, |d| {
                d.child(self.dock_frame_probe())
            })
            .child(
                div()
                    .relative()
                    .w(px(pill.width))
                    .h(px(pill.height))
                    .when(!self.detail_in_transition, |d| {
                        d.child(self.morph_source_probe(
                            pill.corner_radius,
                            pill.cover,
                            pill.cover_corner_radius,
                            pill.edge_margin,
                            !target_collapsed,
                        ))
                    })
                    .child(
                        div()
                            .id("floating-player-collapsed")
                            .relative()
                            .size_full()
                            .rounded(px(pill.corner_radius))
                            .when(!self.detail_in_transition, |d| {
                                d.backdrop_filter(island_glass_filters_with_light(
                                    self.glass_light.value(),
                                ))
                                .bg(island_tint(theme))
                                .shadow(optical_contact_shadow())
                            })
                            .occlude()
                            .on_mouse_move(cx.listener(Self::on_glass_pointer))
                            .on_hover(cx.listener(Self::on_glass_hover))
                            .flex()
                            .items_center()
                            .when(transition.is_some(), |d| d.overflow_hidden())
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .when(!self.detail_in_transition, |d| {
                                d.child(island_glass_rim_overlay(
                                    pill.corner_radius,
                                    island_is_dark(theme),
                                ))
                            })
                            .when_some(transition, |surface, (wide, fade)| {
                                if fade <= 0.001 {
                                    return surface;
                                }
                                let info = self.info_section.read(cx).render_track_info_slot(false, cx);
                                let b = wide.button_size;
                                let gap = wide.transport_gap;
                                let center = pill.play_pause.x + pill.play_pause.width * 0.5;
                                // The single glass shell and artwork move continuously. Non-shared
                                // controls fade before their groups could overlap the narrower pill.
                                surface
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(wide.track_info.x))
                                            .top(px(wide.track_info.y))
                                            .w(px(wide.track_info.width))
                                            .h(px(wide.track_info.height))
                                            .overflow_hidden()
                                            .opacity(fade)
                                            .child(info),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(center - pill.play_pause.width * 0.5 - gap - b))
                                            .top(px(wide.transport.y))
                                            .opacity(fade)
                                            .child(transport_button(
                                                "header-prev-transition",
                                                LISTENFREE_PREVIOUS,
                                                build_tooltip(tr!("PREVIOUS_TRACK", "Previous Track")),
                                                TransportAction::Previous,
                                                b,
                                                wide.button_glyph_size,
                                                theme,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(center + pill.play_pause.width * 0.5 + gap))
                                            .top(px(wide.transport.y))
                                            .opacity(fade)
                                            .child(transport_button(
                                                "header-next-transition",
                                                LISTENFREE_NEXT,
                                                build_tooltip(tr!("NEXT_TRACK", "Next Track")),
                                                TransportAction::Next,
                                                b,
                                                wide.button_glyph_size,
                                                theme,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(pill.expand.x - wide.right_group.width + b))
                                            .top(px(wide.right_group.y))
                                            .w(px((wide.right_group.width - b - wide.right_gap).max(0.0)))
                                            .h(px(wide.right_group.height))
                                            .overflow_hidden()
                                            .opacity(fade)
                                            .child(self.secondary_controls.clone()),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(wide.active_scrubber_row.x))
                                            .top(px(wide.active_scrubber_row.y))
                                            .w(px((wide.active_scrubber_row.width
                                                - (wide.island_width - pill.width))
                                                .max(0.0)))
                                            .h(px(wide.active_scrubber_row.height))
                                            .overflow_hidden()
                                            .opacity(fade)
                                            .child(self.scrubber.clone()),
                                    )
                            })
                            .when(!self.detail_in_transition, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(pill.cover.x))
                                        .top(px(pill.cover.y))
                                        .child(cover),
                                )
                            })
                            .child(
                                div()
                                    .absolute()
                                    .left(px(pill.play_pause.x))
                                    .top(px(pill.play_pause.y))
                                    .child(play_pause),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(pill.expand.x))
                                    .top(px(pill.expand.y))
                                    .child(expand_button),
                            ),
                    ),
            )
    }
}

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Controls);
        let target_collapsed =
            *self.collapsed.read(cx) || *cx.global::<Models>().settings_open.read(cx);
        let reduced = crate::ui::util::reduced_motion_enabled(cx);
        let now = Instant::now();
        if self.glass_light.sample(now, reduced || self.detail_in_transition) {
            // Event-driven: no animation frames after the highlight settles.
            window.request_animation_frame();
        }
        let playing=*self.playback_info.playback_state.read(cx)==PlaybackState::Playing;
        let disc_enabled=target_collapsed && !reduced && !self.detail_in_transition;
        if reduced {
            self.detail_handoff_angle = None;
        }
        // The detail closes at its last painted angle. A collapsed island
        // resumes from that phase; an expanded one freezes it until this track
        // changes or the user collapses the cover.
        if disc_enabled {
            if let Some(angle) = self.detail_handoff_angle.take() {
                self.disc_motion.set_angle(angle);
            }
        }
        let disc=self.disc_motion.sample(now,disc_enabled,playing);
        let held_disc = (!self.detail_in_transition && !reduced)
            .then_some(self.detail_handoff_angle)
            .flatten()
            .map(|angle| (angle, false));
        let bright = crate::ui::util::bright_motion_style(cx);
        let (island_ms, content_ms, shape_curve) = if bright {
            (240, 130, Curve::Island)
        } else {
            (540, 270, Curve::IslandElegant)
        };
        let (shape_t, shape_active) = self.surface_motion.update(now, target_collapsed, reduced, island_ms, shape_curve);
        let (cover_t, cover_active) = self.cover_motion.update(now, target_collapsed, reduced, island_ms, Curve::CubicInOut);
        let (content_t, content_active) = self.island_content_motion.update(now, target_collapsed, reduced, content_ms, Curve::Linear);
        let viewport_width: f32 = window.viewport_size().width.into();
        let geom = compute_expanded_geometry(viewport_width, IslandExtrasPolicy::None);
        if shape_active || cover_active || content_active {
            window.request_animation_frame();
            let pill = island_frame(geom, shape_t, cover_t);
            let fade = (1.0-content_t).min((1.0 - shape_t * 3.5).clamp(0.0, 1.0));
            return self.render_collapsed_pill(pill, Some((geom,fade)), target_collapsed, (target_collapsed && cover_t>0.98).then(||disc.unwrap_or((0.0,false))).or(held_disc), cx);
        }
        if target_collapsed {
            return self.render_collapsed_pill(compute_collapsed_geometry(), None, true, Some(disc.unwrap_or((0.0,false))), cx);
        }

        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let cover = self.info_section.read(cx).render_cover_slot(
            self.info_section.downgrade(),
            geom.cover.width,
            geom.cover_corner_radius,
            true,
            held_disc,
            cx,
        );
        let track_info = self
            .info_section
            .read(cx)
            .render_track_info_slot(false, cx);

        div()
            .relative()
            .w_full()
            .px(px(geom.edge_margin))
            .pt(px(2.0))
            .pb(px(geom.edge_margin))
            .flex()
            .when(!self.detail_in_transition, |d| {
                d.child(self.dock_frame_probe())
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(geom.island_height))
                    .when(!self.detail_in_transition, |d| {
                        d.child(self.morph_source_probe(
                            geom.corner_radius,
                            geom.cover,
                            geom.cover_corner_radius,
                            geom.edge_margin,
                            true,
                        ))
                    })
                    .child(
                        div()
                            .id("floating-player-island")
                            .relative()
                            .size_full()
                            .rounded(px(geom.corner_radius))
                            .when(!self.detail_in_transition, |d| {
                                d.backdrop_filter(island_glass_filters_with_light(
                                    self.glass_light.value(),
                                ))
                                .bg(island_tint(theme))
                                .shadow(optical_contact_shadow())
                            })
                            .occlude()
                            .on_mouse_move(cx.listener(Self::on_glass_pointer))
                            .on_hover(cx.listener(Self::on_glass_hover))
                            .on_any_mouse_down(|_, _, cx| {
                                cx.stop_propagation();
                            })
                            .when(!self.detail_in_transition, |d| {
                                d.child(island_glass_rim_overlay(
                                    geom.corner_radius,
                                    island_is_dark(theme),
                                ))
                            })
                            // 第一行严格保持 ListenFree FloatingPlayer.qml 坐标与顺序：
                            // 封面(14,14,52×52) → 歌曲信息(94,15,min(270,root.w/2-190)) → 走带居中(y=10) → 右侧5键(right=18,y=10)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geom.track_info.x))
                                    .top(px(geom.track_info.y))
                                    .w(px(geom.track_info.width))
                                    .h(px(geom.track_info.height))
                                    .flex()
                                    .items_center()
                                    .overflow_hidden()
                                    .child(track_info),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geom.transport.x))
                                    .top(px(geom.transport.y))
                                    .w(px(geom.transport.width))
                                    .h(px(geom.transport.height))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(self.playback_section.clone()),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geom.right_group.x))
                                    .top(px(geom.right_group.y))
                                    .w(px(geom.right_group.width))
                                    .h(px(geom.right_group.height))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .child(self.secondary_controls.clone()),
                            )
                            // 第二行：时间(94,60,42×18) + 进度条(144,64,h=14) + 剩余时间(48×18)，
                            // 并在右端保留既有 Meliora 扩展入口（宽/中屏平铺，窄窗收进 ⋯ 弹层）。
                            .child(
                                div()
                                    .absolute()
                                    .left(px(geom.active_scrubber_row.x))
                                    .top(px(geom.active_scrubber_row.y))
                                    .w(px(geom.active_scrubber_row.width))
                                    .h(px(geom.active_scrubber_row.height))
                                    .flex()
                                    .items_start()
                                    .child(self.scrubber.clone()),
                            )
                            .when_some(geom.extras_slot, |this, slot| {
                                this.child(
                                    div()
                                        .absolute()
                                        .left(px(slot.x))
                                        .top(px(slot.y))
                                        .w(px(slot.width))
                                        .h(px(slot.height))
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .child(self.extras_controls.clone()),
                                )
                            })
                            // 封面独立锚定在浮岛左侧 (14,14)，保持单击打开播放详情及右键菜单不受行容器遮挡。
                            .when(!self.detail_in_transition, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(geom.cover.x))
                                        .top(px(geom.cover.y))
                                        .child(cover),
                                )
                            }),
                    ),
            )
    }
}

pub struct PlaybackSection {
    info: PlaybackInfo,
}

impl PlaybackSection {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let info = cx.global::<PlaybackInfo>().clone();
            observe_notify(cx, &info.playback_state);
            observe_notify(cx, &info.stop_after_current);

            Self { info }
        })
    }
}

impl Render for PlaybackSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::PlaybackSection);
        let state = *self.info.playback_state.read(cx);
        let stop_after_current = *self.info.stop_after_current.read(cx);
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let geom = compute_expanded_geometry(
            window.viewport_size().width.into(),
            IslandExtrasPolicy::None,
        );

        div()
            .flex()
            .items_center()
            .gap(px(geom.transport_gap))
            .child(transport_button(
                "header-prev-button",
                LISTENFREE_PREVIOUS,
                build_tooltip(tr!("PREVIOUS_TRACK")),
                TransportAction::Previous,
                geom.button_size,
                geom.button_glyph_size,
                theme,
            ))
            .child(
                context("header-play-button-context")
                    .with(
                        prominent_round_button("header-play-button",geom.button_size,
                            geom.button_glyph_size,state==PlaybackState::Playing,theme),
                    )
                    .child(menu().item(menu_check_item(
                        "stop-after-current-menu-item",
                        stop_after_current,
                        tr!("ACTION_STOP_AFTER_CURRENT"),
                        |_, window, cx| {
                            window.dispatch_action(Box::new(StopAfterCurrent), cx);
                        },
                    ))),
            )
            .child(transport_button(
                "header-next-button",
                LISTENFREE_NEXT,
                build_tooltip(tr!("NEXT_TRACK")),
                TransportAction::Next,
                geom.button_size,
                geom.button_glyph_size,
                theme,
            ))
    }
}

/// Reading the high-rate position entity in render invalidates the entire
/// window on every audio update, even when the observer skips notify().
#[derive(Default)]
struct ProgressDisplay {
    position_ms: u64,
    last_draw_ms: u64,
    seek_revision: u64,
    ms_per_pixel: u64,
}

impl ProgressDisplay {
    fn observe(&mut self, position_ms: u64, seek_revision: u64, playing: bool) -> bool {
        let previous = self.position_ms;
        let seek = self.seek_revision != seek_revision;
        self.seek_revision = seek_revision;
        self.position_ms = position_ms;
        seek || position_ms < previous
            || (!playing && position_ms != previous)
            || position_ms / POSITION_DISPLAY_QUANTUM_MS
                != self.last_draw_ms / POSITION_DISPLAY_QUANTUM_MS
            || position_ms.abs_diff(self.last_draw_ms) >= self.ms_per_pixel.max(1)
    }

    fn painted(&mut self, duration_ms: u64, width_px: f32) {
        self.last_draw_ms = self.position_ms;
        // Short tracks can move several pixels per normal display quantum.
        self.ms_per_pixel = if duration_ms == 0 {
            POSITION_DISPLAY_QUANTUM_MS
        } else {
            duration_ms / (width_px.ceil() as u64).max(1)
        };
    }
}

pub struct Scrubber {
    progress: ProgressDisplay,
    duration: Entity<u64>,
    playback_state: Entity<PlaybackState>,
    time_labels: CachedTimeText<(SharedString, SharedString)>,
    track_epoch: u64,
    wave_frame_scheduled: bool,
}

impl Scrubber {
    fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let position_model = cx.global::<PlaybackInfo>().position.clone();
            let duration_model = cx.global::<PlaybackInfo>().duration.clone();
            let playback_state_model = cx.global::<PlaybackInfo>().playback_state.clone();
            let position_ms = *position_model.read(cx);
            cx.observe(&position_model, |this: &mut Self, pos, cx| {
                let revision = cx.global::<PlaybackInterface>().seek_revision();
                let playing = *this.playback_state.read(cx) == PlaybackState::Playing;
                if this.progress.observe(*pos.read(cx), revision, playing)
                    && !*cx.global::<Models>().immersive.read(cx)
                {
                    cx.notify();
                }
            })
            .detach();
            observe_notify(cx, &duration_model);
            observe_notify(cx, &playback_state_model);
            let track_model = cx.global::<PlaybackInfo>().current_track.clone();
            cx.observe(&track_model, |this: &mut Self, _, cx| {
                this.track_epoch = this.track_epoch.wrapping_add(1);
                cx.notify();
            })
            .detach();

            Self {
                progress: ProgressDisplay {
                    position_ms,
                    ..Default::default()
                },
                duration: duration_model,
                playback_state: playback_state_model,
                // 整秒键缓存：u64::MAX 种子永不匹配真实秒数，强制首建。
                time_labels: CachedTimeText::unseeded(),
                track_epoch: 0,
                wave_frame_scheduled: false,
            }
        })
    }
}

impl Render for Scrubber {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::Scrubber);
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let playing = *self.playback_state.read(cx) == PlaybackState::Playing;
        if crate::ui::radio_wave::current_track_is_live_radio(cx) {
            let geom = compute_expanded_geometry(
                window.viewport_size().width.into(),
                IslandExtrasPolicy::None,
            );
            let reduced = crate::ui::util::reduced_motion_enabled(cx);
            if playing && !reduced && !self.wave_frame_scheduled {
                self.wave_frame_scheduled = true;
                cx.on_next_animation_frame(window, |this, _, cx| {
                    this.wave_frame_scheduled = false;
                    if !*cx.global::<crate::ui::models::Models>().immersive.read(cx)
                        && *this.playback_state.read(cx) == PlaybackState::Playing
                        && crate::ui::radio_wave::current_track_is_live_radio(cx)
                    {
                        cx.notify();
                    }
                });
            }
            let wave_color = theme.slider_foreground;
            let wave_glow = Rgba::new(wave_color.red, wave_color.green, wave_color.blue, 0.24);
            return div()
                .w_full()
                .h_full()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .px(px(2.0))
                .child(
                    div()
                        .w_full()
                        .h(px((geom.active_progress_bar.height + 6.0).max(16.0)))
                        .child(crate::ui::radio_wave::live_wave_bar(
                            ("island-live-radio-wave", self.track_epoch),
                            2.4,
                            4.2,
                            wave_color,
                            Some(wave_glow),
                            playing,
                            reduced,
                            window,
                        )),
                );
        }
        let position_ms = self.progress.position_ms;
        let duration_ms = *self.duration.read(cx);
        let position_secs = position_ms / 1_000;
        let duration_secs = duration_ms / 1_000;

        let (position_text, remaining_text) = self.time_labels.resolve(
            position_secs,
            duration_secs,
            |position_secs, duration_secs| {
                let remaining_secs = duration_secs.saturating_sub(position_secs);
                (
                    SharedString::from(format_duration(position_secs as i64, true)),
                    SharedString::from(format!(
                        "-{}",
                        format_duration(remaining_secs as i64, true)
                    )),
                )
            },
        );

        let geom = compute_expanded_geometry(
            window.viewport_size().width.into(),
            IslandExtrasPolicy::None,
        );
        self.progress.painted(
            duration_ms,
            geom.active_progress_bar.width * window.scale_factor(),
        );
        let dark = theme.text.red > 0.5;
        let handle_ms = if crate::ui::util::reduced_motion_enabled(cx) {
            0
        } else {
            crate::ui::util::motion_duration_ms(cx, 120)
        };
        let track_epoch = self.track_epoch;
        let scrubber = cx.entity().downgrade();
        let scrubber_wheel = scrubber.clone();

        div()
            .w_full()
            .h_full()
            .min_w(px(0.0))
            .flex()
            .items_start()
            .gap(px(geom.progress_gap))
            .text_size(px(geom.time_label_px))
            .font_weight(FontWeight::NORMAL)
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(geom.active_current_time.width))
                    .h(px(geom.active_current_time.height))
                    .flex()
                    .items_center()
                    .justify_start()
                    .line_height(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(position_text),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .mt(px(geom.active_progress_bar.y - geom.active_scrubber_row.y))
                    .h(px(geom.active_progress_bar.height))
                    .flex()
                    .items_center()
                    .on_scroll_wheel(move |ev: &ScrollWheelEvent, _, cx| {
                        if duration_ms == 0 {
                            return;
                        }
                        let dy = ev.delta.pixel_delta(px(1.0)).y.as_f32();
                        if dy != 0.0
                            && scrubber_wheel
                                .read_with(cx, |this, _| this.track_epoch == track_epoch)
                                .unwrap_or(false)
                        {
                            let pos = *cx.global::<PlaybackInfo>().position.read(cx);
                            let frac = (pos as f64 / duration_ms as f64
                                + 0.04 * f64::from(dy.signum()))
                            .clamp(0.0, 1.0);
                            seek_to_fraction(frac, duration_ms, cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        slider()
                            .w_full()
                            .h_full()
                            .rounded(px(geom.progress_track_radius))
                            .id(("scrubber-back", self.track_epoch))
                            .original_progress(
                                geom.progress_track_thickness,
                                false,
                                true,
                                dark,
                                handle_ms,
                            )
                            .original_handle_color(if dark {
                                rgb(0xf5f7f8)
                            } else {
                                theme.slider_foreground
                            })
                            .bg(rgba(if dark { 0xffffff4b } else { 0x6b74793e }))
                            .text_color(theme.slider_foreground)
                            .time_preview(duration_ms)
                            .commit_on_release()
                            .value(if duration_ms > 0 {
                                position_ms as f32 / duration_ms as f32
                            } else {
                                0.0
                            })
                            .on_change(move |v, _, cx| {
                                // 保留既有门控；ListenFree 拖动期间仅预览，松手才 seek。
                                // A queued track change can precede the next layout/paint.
                                // Do not apply a gesture from the previous track to its successor.
                                if scrubber
                                    .read_with(cx, |this, _| this.track_epoch == track_epoch)
                                    .unwrap_or(false)
                                {
                                    seek_to_fraction(v as f64, duration_ms, cx);
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(geom.active_remaining_time.width))
                    .h(px(geom.active_remaining_time.height))
                    .flex()
                    .items_center()
                    .justify_end()
                    .line_height(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(remaining_text),
            )
    }
}

fn resolve_display_volume(
    prop_value: f32,
    state: &VerticalVolumeDragState,
    now: Instant,
) -> f32 {
    let prop = if prop_value.is_finite() {
        prop_value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let echo_pending = state.released_at.is_some_and(|at| {
        now.saturating_duration_since(at) < VOLUME_ECHO_GRACE
            && (prop - state.drag_value).abs() > VOLUME_ECHO_EPSILON
    });
    if state.dragging || echo_pending {
        if state.drag_value.is_finite() {
            state.drag_value.clamp(0.0, 1.0)
        } else {
            prop
        }
    } else {
        prop
    }
}

#[derive(Clone)]
struct VerticalVolumeDragState {
    hovered: bool,
    hover_tween: round_button_motion::Tween,
    press_tween: round_button_motion::Tween,
    dragging: bool,
    drag_value: f32,
    released_at: Option<Instant>,
}

impl VerticalVolumeDragState {
    /// Apple Liquid Glass magnifying droplet dimensions & optical motion factors:
    /// rest `13×7` -> hover `15×8.2` -> press `19.5×11`, 0 idle frames when settled.
    fn handle_motion(&mut self, now: Instant, ms: u64) -> (f32, f32, f32, f32, bool) {
        let target_hover = if self.hovered || self.dragging {
            1.0
        } else {
            0.0
        };
        let target_press = if self.dragging { 1.0 } else { 0.0 };
        let hover_t = self.hover_tween.step(now, target_hover, ms);
        let press_t = self.press_tween.step(now, target_press, ms);
        let width = 13.0 + 2.0 * hover_t + 4.5 * press_t;
        let height = 7.0 + 1.2 * hover_t + 2.8 * press_t;
        let active = self.hover_tween.active() || self.press_tween.active();
        (width, height, hover_t, press_t, active)
    }

    fn new() -> Self {
        Self {
            hovered: false,
            hover_tween: round_button_motion::Tween::new(0.0),
            press_tween: round_button_motion::Tween::new(0.0),
            dragging: false,
            drag_value: 0.0,
            released_at: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum VerticalVolumeEvent {
    DragStart(f32),
    DragMove(f32),
    DragEnd(f32),
    DragCancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum VolumeThrottleAction {
    /// 无需动作（无变化、已合并到现有尾沿定时或已取消）。
    None,
    /// 立即向后端提交 `value`，并在 `cancel_timer` 为真时取消旧尾沿任务。
    EmitNow { value: f32, cancel_timer: bool },
    /// 将最新值合并进单次尾沿定时；仅在需要新建任务时携带 `(generation, delay)`。
    CoalesceTrailing {
        schedule_after: Option<(u64, Duration)>,
    },
    /// 取消既有尾沿定时，不提交任何值。
    CancelTimer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum VolumeTimerOutcome {
    Emit(f32),
    WaitRemaining(Duration),
    Cancel,
}

/// 竖向音量滑杆的 33ms 节流 + 单次可取消尾沿提交状态机。
///
/// 窗口内多次快移只更新 `pending_value` 并复用同一个尾沿定时（最多 1 个活动任务）；
/// 尾沿到期时仅在拖动仍有效且代号匹配时提交最新值。松手（`finish_drag`）取消定时并在
/// 仍有未提交值时补发一次，已由尾沿提交相同值时不重复回放。`cancel`（丢失按键状态、
/// Escape、折叠、静音、滚轮或销毁）丢弃 `pending_value` 并递增代号，避免旧值回放。
struct VolumeCommitThrottle {
    interval: Duration,
    dragging: bool,
    last_emit: Option<Instant>,
    last_emitted_value: Option<f32>,
    pending_value: Option<f32>,
    timer_armed: bool,
    generation: u64,
}

impl VolumeCommitThrottle {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            dragging: false,
            last_emit: None,
            last_emitted_value: None,
            pending_value: None,
            timer_armed: false,
            generation: 0,
        }
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn disarm_timer(&mut self) -> bool {
        let had_timer = self.timer_armed;
        if had_timer {
            self.timer_armed = false;
            self.generation = self.generation.wrapping_add(1);
        }
        had_timer
    }

    fn begin_drag(&mut self, raw_value: f32, now: Instant) -> VolumeThrottleAction {
        if !raw_value.is_finite() {
            return VolumeThrottleAction::None;
        }
        let value = raw_value.clamp(0.0, 1.0);
        let cancel_timer = self.disarm_timer();
        self.pending_value = None;
        self.dragging = true;
        self.last_emit = Some(now);
        self.last_emitted_value = Some(value);
        VolumeThrottleAction::EmitNow {
            value,
            cancel_timer,
        }
    }

    fn on_drag_move(&mut self, raw_value: f32, now: Instant) -> VolumeThrottleAction {
        if !self.dragging || !raw_value.is_finite() {
            return VolumeThrottleAction::None;
        }
        let value = raw_value.clamp(0.0, 1.0);
        if self.last_emitted_value == Some(value) {
            self.pending_value = None;
            return if self.disarm_timer() {
                VolumeThrottleAction::CancelTimer
            } else {
                VolumeThrottleAction::None
            };
        }

        let elapsed = self
            .last_emit
            .map_or(self.interval, |last| now.saturating_duration_since(last));
        if elapsed >= self.interval {
            let cancel_timer = self.disarm_timer();
            self.pending_value = None;
            self.last_emit = Some(now);
            self.last_emitted_value = Some(value);
            return VolumeThrottleAction::EmitNow {
                value,
                cancel_timer,
            };
        }

        self.pending_value = Some(value);
        if self.timer_armed {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: None,
            }
        } else {
            self.timer_armed = true;
            self.generation = self.generation.wrapping_add(1);
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((self.generation, self.interval - elapsed)),
            }
        }
    }

    fn on_trailing_timer(&mut self, generation: u64, now: Instant) -> VolumeTimerOutcome {
        if !self.dragging || !self.timer_armed || self.generation != generation {
            return VolumeTimerOutcome::Cancel;
        }
        if let Some(last_emit) = self.last_emit {
            let elapsed = now.saturating_duration_since(last_emit);
            if elapsed < self.interval {
                return VolumeTimerOutcome::WaitRemaining(self.interval - elapsed);
            }
        }
        self.timer_armed = false;
        let Some(value) = self.pending_value.take() else {
            return VolumeTimerOutcome::Cancel;
        };
        if self.last_emitted_value == Some(value) {
            return VolumeTimerOutcome::Cancel;
        }
        self.last_emit = Some(now);
        self.last_emitted_value = Some(value);
        VolumeTimerOutcome::Emit(value)
    }

    fn finish_drag(&mut self, raw_value: f32, now: Instant) -> VolumeThrottleAction {
        if !self.dragging {
            return VolumeThrottleAction::None;
        }
        self.dragging = false;
        let cancel_timer = self.disarm_timer();
        let pending = self.pending_value.take();
        let target = if raw_value.is_finite() {
            raw_value.clamp(0.0, 1.0)
        } else if let Some(value) = pending {
            value
        } else {
            return if cancel_timer {
                VolumeThrottleAction::CancelTimer
            } else {
                VolumeThrottleAction::None
            };
        };

        let needs_emit = pending.is_some() || self.last_emitted_value != Some(target);
        if needs_emit {
            self.last_emit = Some(now);
            self.last_emitted_value = Some(target);
            VolumeThrottleAction::EmitNow {
                value: target,
                cancel_timer,
            }
        } else if cancel_timer {
            VolumeThrottleAction::CancelTimer
        } else {
            VolumeThrottleAction::None
        }
    }

    fn cancel(&mut self) -> bool {
        self.dragging = false;
        self.pending_value = None;
        self.disarm_timer()
    }
}

type VolumeEventHandler = dyn FnMut(VerticalVolumeEvent, &mut App);

/// 竖向音量滑杆（用于向上展开的浮岛音量胶囊）：
/// 由宿主 `SecondaryControls` 的 `VolumeCommitThrottle` 执行 33ms 节流、单次可取消尾沿提交
/// 与松手去重；本元素负责绘制、`VOLUME_ECHO_GRACE` 回显宽限与 `pressed_button.is_none()` 防粘滞保护。
struct VerticalVolumeSlider {
    id: ElementId,
    style: StyleRefinement,
    value: f32,
    interactive: bool,
    drag_state: Entity<VerticalVolumeDragState>,
    on_event: Rc<RefCell<VolumeEventHandler>>,
}

impl Styled for VerticalVolumeSlider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for VerticalVolumeSlider {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for VerticalVolumeSlider {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        // ProgressBar.qml's MouseArea fills the 18 px slider, leaving
        // the capsule margins available for hover without a volume jump.
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let track_w = px(4.0);
        let track_x = bounds.origin.x + (bounds.size.width - track_w) / 2.0;
        let track_bounds = Bounds {
            origin: point(track_x, bounds.origin.y),
            size: size(track_w, bounds.size.height),
        };
        let track_radius = Corners::all(track_w / 2.0);
        let prop_value = self.value.clamp(0.0, 1.0);

        let drag_entity = self.drag_state.clone();
        let now = Instant::now();
        let display_value = resolve_display_volume(prop_value, drag_entity.read(cx), now);

        let theme = meliora_ui_core::canvas_background::glass_theme(cx);

        let dark = theme.text.red > 0.5;
        if self.interactive { window.set_cursor_style(CursorStyle::PointingHand, hitbox); }

        // 轨道底色
        window.paint_quad(quad(
            track_bounds,
            track_radius,
            rgba(if dark { 0x59636aff } else { 0x6b747952 }),
            Edges::all(px(0.0)),
            rgb(0x000000),
            BorderStyle::Solid,
        ));

        // 自底向上填充
        let fill_h = bounds.size.height * display_value;
        let fill_bounds = Bounds {
            origin: point(track_x, bounds.origin.y + bounds.size.height - fill_h),
            size: size(track_w, fill_h),
        };
        if fill_h > px(0.0) {
            window.paint_quad(quad(
                fill_bounds,
                track_radius.clamp_radii_for_quad_size(fill_bounds.size),
                theme.slider_foreground,
                Edges::all(px(0.0)),
                rgb(0x000000),
                BorderStyle::Solid,
            ));
        }

        let ms = if crate::ui::util::reduced_motion_enabled(cx) {
            0
        } else {
            crate::ui::util::motion_duration_ms(cx, 150)
        };
        let hovered = self.interactive && hitbox.is_hovered(window);
        let (width, height, hover_t, press_t, active) = drag_entity.update(cx, |state, _| {
            state.hovered = hovered;
            state.handle_motion(Instant::now(), ms)
        });
        if active {
            window.request_animation_frame();
        }
        let knob_center_y = bounds.origin.y + bounds.size.height * (1.0 - display_value);
        let knob_y = knob_center_y - px(height / 2.0);
        let knob_x = bounds.origin.x + (bounds.size.width - px(width)) / 2.0;
        let knob_bounds = Bounds {
            origin: point(knob_x, knob_y),
            size: size(px(width), px(height)),
        };
        meliora_ui_core::glass::paint_liquid_glass_thumb(
            window,
            knob_bounds,
            px(height / 2.0),
            dark,
            press_t,
            hover_t,
        );

        if !self.interactive { return; }
        let top_y: f32 = bounds.origin.y.into();
        let height: f32 = bounds.size.height.into();
        let on_event_down = self.on_event.clone();
        let drag_down = drag_entity.clone();
        let hitbox_down = hitbox.clone();

        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            if !hitbox_down.is_hovered(window) {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();

            // A second press selects its own position, exactly as in
            // ProgressBar.qml. Click count must never force full volume.
            let y: f32 = ev.position.y.into();
            let value = normalized_vertical_volume(y, top_y, height);
            drag_down.update(cx, |state, cx_state| {
                state.dragging = true;
                state.released_at = None;
                state.drag_value = value;
                cx_state.notify();
            });
            (on_event_down.borrow_mut())(VerticalVolumeEvent::DragStart(value), cx);
        });

        let on_event_move = self.on_event.clone();
        let drag_move = drag_entity.clone();
        let hitbox_move = hitbox.clone();

        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let hovered = hitbox_move.is_hovered(window);
            let event = drag_move.update(cx, |state, cx_state| {
                if state.hovered != hovered {
                    state.hovered = hovered;
                    cx_state.notify();
                }
                if !state.dragging {
                    return None;
                }
                if ev.pressed_button.is_none() {
                    state.dragging = false;
                    state.released_at = None;
                    cx_state.notify();
                    return Some(VerticalVolumeEvent::DragCancel);
                }
                let y: f32 = ev.position.y.into();
                let value = normalized_vertical_volume(y, top_y, height);
                if state.drag_value != value {
                    state.drag_value = value;
                    cx_state.notify();
                    Some(VerticalVolumeEvent::DragMove(value))
                } else {
                    None
                }
            });
            if let Some(event) = event {
                (on_event_move.borrow_mut())(event, cx);
            }
        });

        let on_event_up = self.on_event.clone();
        let drag_up = drag_entity;

        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _: &mut Window, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            let event = drag_up.update(cx, |state, cx_state| {
                if !state.dragging {
                    return None;
                }
                state.dragging = false;
                state.released_at = Some(Instant::now());
                cx_state.notify();
                Some(VerticalVolumeEvent::DragEnd(state.drag_value))
            });
            if let Some(event) = event {
                (on_event_up.borrow_mut())(event, cx);
            }
        });
    }
}

/// ListenFree 浮岛右侧固定 5 键组：收藏 / 模式 / 队列 / 音量（向上展开胶囊）/ 收起。
pub struct SecondaryControls {
    info: PlaybackInfo,
    info_section: Entity<InfoSection>,
    show_queue: Entity<bool>,
    show_lyrics: Entity<bool>,
    collapsed: Entity<bool>,
    immersive: Entity<bool>,
    owner_window_id: Option<WindowId>,
    mode_cached: meliora_settings::playback::PlaybackMode,
    volume_button_hovered: bool,
    volume_capsule_hovered: bool,
    volume_height_motion: MotionValue,
    volume_content_motion: MotionValue,
    volume_throttle: VolumeCommitThrottle,
    volume_trailing_task: Option<Task<()>>,
    volume_drag_state: Entity<VerticalVolumeDragState>,
    volume_wheel_debt: f32,
    _escape_observer: Subscription,
}

impl SecondaryControls {
    pub fn new(cx: &mut App, show_queue: Entity<bool>, show_lyrics: Entity<bool>) -> Entity<Self> {
        let info_section = InfoSection::new(cx);
        let collapsed = cx.new(|_| false);
        Self::new_with_controls(cx, show_queue, show_lyrics, info_section, collapsed)
    }

    pub(crate) fn new_with_controls(
        cx: &mut App,
        show_queue: Entity<bool>,
        show_lyrics: Entity<bool>,
        info_section: Entity<InfoSection>,
        collapsed: Entity<bool>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let info = cx.global::<PlaybackInfo>().clone();
            let immersive = cx.global::<Models>().immersive.clone();
            let volume_drag_state = cx.new(|_| VerticalVolumeDragState::new());
            observe_notify(cx, &info.volume);
            observe_notify(cx, &info.playback_state);
            observe_notify(cx, &info.shuffling);
            observe_notify(cx, &info.repeating);
            observe_notify(cx, &info.stop_after_current);
            observe_notify(cx, &info_section);
            observe_notify(cx, &show_queue);
            observe_notify(cx, &show_lyrics);
            observe_notify(cx, &volume_drag_state);
            for hidden in [&collapsed, &immersive] {
                cx.observe(hidden, |this: &mut Self, model, cx| {
                    if *model.read(cx) {
                        this.dismiss_volume_capsule(cx);
                        this.volume_height_motion = MotionValue::new(false);
                        this.volume_content_motion = MotionValue::new(false);
                    }
                })
                .detach();
            }

            let escape_observer = cx.observe_keystrokes(move |this, event, window, cx| {
                let blocked_context = event.context_stack.iter().any(|ctx| {
                    VOLUME_ESCAPE_BLOCKED_CONTEXTS
                        .iter()
                        .any(|name| ctx.contains(name))
                });
                if !should_dismiss_volume_on_observed_escape(
                    &event.keystroke.key,
                    event.keystroke.modifiers.modified(),
                    event.action.is_some(),
                    blocked_context,
                ) {
                    return;
                }
                let window_id = window.window_handle().window_id();
                this.dismiss_volume_capsule_for_window(window_id, cx);
            });

            let settings = cx.global::<SettingsGlobal>().model.clone();
            let mode_cached = settings.read(cx).playback.default_mode.unwrap_or_default();
            cx.observe(&settings, |this: &mut Self, model, cx| {
                let next = model.read(cx).playback.default_mode.unwrap_or_default();
                if next != this.mode_cached {
                    this.mode_cached = next;
                    cx.notify();
                }
            })
            .detach();

            Self {
                info,
                info_section,
                show_queue,
                show_lyrics,
                collapsed,
                immersive,
                owner_window_id: None,
                mode_cached,
                volume_button_hovered: false,
                volume_capsule_hovered: false,
                volume_height_motion: MotionValue::new(false),
                volume_content_motion: MotionValue::new(false),
                volume_throttle: VolumeCommitThrottle::new(SLIDER_CHANGE_INTERVAL),
                volume_trailing_task: None,
                volume_drag_state,
                volume_wheel_debt: 0.0,
                _escape_observer: escape_observer,
            }
        })
    }

    fn is_volume_capsule_visible(&self, cx: &App) -> bool {
        // FloatingPlayer.qml: the two hit targets form one hover area.
        // The observed slider owns the press even outside that area. Keeping
        // a second drag flag here could leave the capsule open after a wheel.
        self.volume_button_hovered || self.volume_capsule_hovered
            || self.volume_drag_state.read(cx).dragging
    }

    fn cancel_volume_drag(&mut self, cx: &mut Context<Self>) {
        self.volume_throttle.cancel();
        drop(self.volume_trailing_task.take());
        self.volume_wheel_debt = 0.0;
        self.volume_drag_state.update(cx, |state, cx| {
            if state.dragging || state.released_at.is_some() {
                state.dragging = false;
                state.released_at = None;
                cx.notify();
            }
        });
    }

    /// Updates the local slider/percentage/icon immediately on frame 0 and sends
    /// a coalesced `SetVolume` command so rapid wheel ticks never pile up behind
    /// uncoalesced serial `AdjustVolume` IPC round-trips.
    fn apply_optimistic_volume(&mut self, target: f64, cx: &mut Context<Self>) {
        if !target.is_finite() {
            return;
        }
        let next = target.clamp(0.0, 1.0);
        let now = Instant::now();
        self.volume_throttle.cancel();
        drop(self.volume_trailing_task.take());
        self.volume_drag_state.update(cx, |state, cx_state| {
            state.dragging = false;
            state.drag_value = next as f32;
            state.released_at = Some(now);
            cx_state.notify();
        });
        cx.global::<PlaybackInterface>().set_volume(next);
        cx.notify();
    }

    fn handle_volume_wheel(&mut self, delta: ScrollDelta, cx: &mut Context<Self>) {
        let step = volume_wheel_delta_from_scroll(delta, &mut self.volume_wheel_debt);
        if step == 0.0 {
            return;
        }
        let now = Instant::now();
        let backend_vol = *self.info.volume.read(cx) as f32;
        let current = f64::from(resolve_display_volume(
            backend_vol,
            self.volume_drag_state.read(cx),
            now,
        ));
        let next = (current + step).clamp(0.0, 1.0);
        self.apply_optimistic_volume(next, cx);
    }

    fn schedule_volume_trailing_task(
        &mut self,
        generation: u64,
        initial_delay: Duration,
        cx: &mut Context<Self>,
    ) {
        drop(self.volume_trailing_task.take());
        self.volume_trailing_task = Some(cx.spawn(async move |this, cx| {
            let mut delay = initial_delay;
            loop {
                cx.background_executor().timer(delay).await;
                let next_wait = this.update(cx, |this, cx| {
                    match this
                        .volume_throttle
                        .on_trailing_timer(generation, Instant::now())
                    {
                        VolumeTimerOutcome::Emit(value) => {
                            this.volume_trailing_task = None;
                            cx.global::<PlaybackInterface>().set_volume(value as f64);
                            None
                        }
                        VolumeTimerOutcome::WaitRemaining(remaining) => {
                            Some(remaining.max(Duration::from_millis(1)))
                        }
                        VolumeTimerOutcome::Cancel => {
                            if this.volume_throttle.generation() == generation {
                                this.volume_trailing_task = None;
                            }
                            None
                        }
                    }
                });
                match next_wait {
                    Ok(Some(remaining)) => delay = remaining,
                    Ok(None) | Err(_) => break,
                }
            }
        }));
    }

    fn apply_volume_throttle_action(
        &mut self,
        action: VolumeThrottleAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            VolumeThrottleAction::None => {}
            VolumeThrottleAction::EmitNow {
                value,
                cancel_timer,
            } => {
                if cancel_timer {
                    drop(self.volume_trailing_task.take());
                }
                cx.global::<PlaybackInterface>().set_volume(value as f64);
            }
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, delay)),
            } => {
                self.schedule_volume_trailing_task(generation, delay, cx);
            }
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: None,
            } => {}
            VolumeThrottleAction::CancelTimer => {
                drop(self.volume_trailing_task.take());
            }
        }
    }

    fn handle_volume_slider_event(&mut self, event: VerticalVolumeEvent, cx: &mut Context<Self>) {
        let now = Instant::now();
        match event {
            VerticalVolumeEvent::DragStart(value) => {
                let action = self.volume_throttle.begin_drag(value, now);
                self.apply_volume_throttle_action(action, cx);
                cx.notify();
            }
            VerticalVolumeEvent::DragMove(value) => {
                let action = self.volume_throttle.on_drag_move(value, now);
                self.apply_volume_throttle_action(action, cx);
            }
            VerticalVolumeEvent::DragEnd(value) => {
                let action = self.volume_throttle.finish_drag(value, now);
                self.apply_volume_throttle_action(action, cx);
            }
            VerticalVolumeEvent::DragCancel => {
                self.cancel_volume_drag(cx);
            }
        }
    }

    fn dismiss_volume_capsule(&mut self, cx: &mut Context<Self>) -> bool {
        let was_visible = self.is_volume_capsule_visible(cx);
        self.cancel_volume_drag(cx);
        self.volume_button_hovered = false;
        self.volume_capsule_hovered = false;
        if was_visible {
            cx.notify();
        }
        was_visible
    }

    pub(crate) fn dismiss_volume_capsule_for_window(
        &mut self,
        window_id: WindowId,
        cx: &mut Context<Self>,
    ) -> bool {
        let modal_active = cx
            .try_global::<ModalActive>()
            .is_some_and(|modal| modal.active_in(window_id));
        if !can_dismiss_volume_capsule(
            self.owner_window_id == Some(window_id),
            self.is_volume_capsule_visible(cx),
            *self.collapsed.read(cx),
            *self.immersive.read(cx),
            modal_active,
        ) {
            return false;
        }
        self.dismiss_volume_capsule(cx)
    }
}

impl Render for SecondaryControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner_window_id = Some(window.window_handle().window_id());
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let geom = compute_expanded_geometry(
            window.viewport_size().width.into(),
            IslandExtrasPolicy::None,
        );

        let (has_track, is_liked_filled) = self.info_section.read(cx).favorite_state(cx);

        let volume = *self.info.volume.read(cx);
        let prev_volume = *self.info.prev_volume.read(cx);
        let now = Instant::now();
        let display_volume =
            resolve_display_volume(volume as f32, self.volume_drag_state.read(cx), now);
        let (volume_target, _) = volume_toggle_target(f64::from(display_volume), prev_volume);
        let volume_icon = listenfree_volume_icon(display_volume as f64);
        let hidden = *self.collapsed.read(cx) || *self.immersive.read(cx);
        let volume_expanded = !hidden && self.is_volume_capsule_visible(cx);
        let reduced = hidden || crate::ui::util::reduced_motion_enabled(cx);
        let bright = crate::ui::util::bright_motion_style(cx);
        let (vol_h_ms, vol_c_ms, vol_curve) = if bright {
            (180, 140, Curve::CubicOut)
        } else {
            (380, 280, Curve::IslandElegant)
        };
        let (height_t, height_active) = self.volume_height_motion.update(now, volume_expanded, reduced, vol_h_ms, vol_curve);
        let (content_t, content_active) = self.volume_content_motion.update(now, volume_expanded, reduced, vol_c_ms, Curve::CubicOut);
        if height_active || content_active { window.request_animation_frame(); }
        let capsule_visible = volume_expanded || height_t > 0.001;


        let queue_active = *self.show_queue.read(cx);
        let show_queue = self.show_queue.clone();
        let show_lyrics = self.show_lyrics.clone();
        let info_section_for_like = self.info_section.clone();
        let collapsed = self.collapsed.clone();

        // 1. 收藏按钮（ListenFree 首位）
        let favorite_button=island_round_button("info-like",geom.button_size,geom.button_glyph_size,
            if is_liked_filled{LISTENFREE_HEART_FILLED}else{LISTENFREE_HEART},
            if is_liked_filled&&has_track{theme.liked_song}else{theme.text},has_track,theme)
            .when(!has_track, |this| {
                this.tooltip(build_tooltip(tr!("LIKE_UNAVAILABLE", "No library track")))
            })
            .when(has_track, |this| {
                this.tooltip(build_tooltip(info_section::like_action_label(
                    is_liked_filled,
                )))
            })
            .when(has_track, |this| {
                this.on_click(move |_, _, cx| {
                    info_section_for_like.update(cx, |section, cx| {
                        section.toggle_current_like(cx);
                    });
                })
            });

        // Original RoundIconButton: short cycle, hold 700 ms for Endless.
        let mode_base=div().id("floating-mode-button").size(px(geom.button_size))
            .rounded_full().flex().items_center().justify_center().flex_shrink_0().cursor_pointer();
        let bg=theme.background_primary;
        let dark=(0.2126*bg.red+0.7152*bg.green+0.0722*bg.blue)<0.5;
        let mode_button=original_mode_button::original_mode_button(mode_base,"floating-mode-button",
            geom.button_size,geom.button_glyph_size,if dark{rgb(0xeef2f5)}else{rgb(0x394149)},dark,true,window,cx);
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);

        // 3. 队列按钮（保持与右侧歌词面板互斥）
        let queue_button=island_round_button("queue-button",geom.button_size,geom.button_glyph_size,LISTENFREE_QUEUE,
            if queue_active{theme.playback_button_toggled}else{theme.text},true,theme)
            .tooltip(build_tooltip(tr!("QUEUE_TITLE")))
            .on_click(move |_, _, cx| {
                let next = !*show_queue.read(cx);
                show_queue.update(cx, |m, cx| {
                    *m = next;
                    cx.notify();
                });
                if next {
                    show_lyrics.update(cx, |m, cx| {
                        *m = false;
                        cx.notify();
                    });
                }
            });

        // 4. 音量按钮 + 悬停向上展开竖向胶囊（拖动中移出热区仍保持展开）
        let volume_pct = (display_volume * 100.0).round() as i32;
        let weak_for_slider = cx.entity().downgrade();
        let weak_for_capsule_hover = cx.entity().downgrade();
        let weak_for_button_hover = cx.entity().downgrade();
        let weak_for_button_wheel = cx.entity().downgrade();
        let weak_for_button_mute = cx.entity().downgrade();
        let weak_for_capsule_wheel = cx.entity().downgrade();
        let weak_for_capsule_mute = cx.entity().downgrade();
        let weak_for_esc = cx.entity().downgrade();

        let volume_control = div()
            .id("volume-control")
            .relative()
            .flex_shrink_0()
            .size(px(geom.button_size))
            .on_action(move |_: &ClosePopover, window, cx| {
                let window_id = window.window_handle().window_id();
                let dismissed = weak_for_esc
                    .update(cx, |this, cx| {
                        this.dismiss_volume_capsule_for_window(window_id, cx)
                    })
                    .unwrap_or(false);
                if !dismissed {
                    cx.propagate();
                }
            })
            .on_hover(move |hovered: &bool, _, cx| {
                let hovered = *hovered;
                let _ = weak_for_button_hover.update(cx, |this, cx| {
                    if this.volume_button_hovered != hovered {
                        this.volume_button_hovered = hovered;
                        cx.notify();
                    }
                });
            })
            .on_scroll_wheel(move |ev, _, cx| scroll_volume(&weak_for_button_wheel, ev, cx))
            .child(
                island_round_button("volume-button",geom.button_size,geom.button_glyph_size,volume_icon,theme.text,true,theme)
                    .when(capsule_visible, |button| button.opacity(0.0))
                    .on_click(move |_, _, cx| {
                        let _ = weak_for_button_mute
                            .update(cx, |this, cx| this.apply_optimistic_volume(volume_target, cx));
                    })
                    .tooltip(build_tooltip(volume_mute_tooltip(display_volume <= 0.0))),
            )
            .when(capsule_visible, |this| {
                let capsule = geom.volume_capsule;
                let capsule_w = capsule.width;
                let h = capsule_w + (capsule.expanded_height - capsule_w) * height_t;
                let slider_h = (h - (capsule.expanded_height - capsule.slider_height)).max(0.0);
                let content_visible = h >= capsule.expanded_height - capsule.slider_height;

                this.child(deferred(
                    div()
                        .id("volume-capsule")
                        .absolute()
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .w(px(capsule_w))
                        .h(px(h))
                        .rounded(px(capsule.corner_radius))
                        .backdrop_filter(vec![Filter::LiquidGlass {
                            blur: px(4.0), edge: px(10.0),
                            thickness: px(18.0), reflection: 0.90,
                            light_x: Filter::DEFAULT_GLASS_LIGHT_X,
                        }])
                        .bg(if dark {
                            Rgba::new(0.08, 0.10, 0.14, 0.36)
                        } else {
                            Rgba::new(1.0, 1.0, 1.0, 0.42)
                        })
                        .border_1()
                        .border_color(if dark { rgba(0xffffff_52) } else { rgba(0xffffff_dc) })
                        .shadow(optical_contact_shadow())
                        .occlude()
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(px(if content_visible { capsule.value_y } else { 0.0 }))
                        .on_any_mouse_down(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_hover(move |hovered: &bool, _, cx| {
                            let hovered = *hovered;
                            let _ = weak_for_capsule_hover.update(cx, |this, cx| {
                                if this.volume_capsule_hovered != hovered {
                                    this.volume_capsule_hovered = hovered;
                                    cx.notify();
                                }
                            });
                        })
                        .on_scroll_wheel(move |ev, _, cx| scroll_volume(&weak_for_capsule_wheel, ev, cx))
                        .when(content_visible, |card| card.child(
                            div()
                                .id("volume-capsule-value")
                                .opacity(content_t)
                                .flex_shrink_0()
                                .h(px(capsule.slider_y - capsule.value_y))
                                .flex()
                                .items_start()
                                .justify_center()
                                .text_size(px(capsule.value_px))
                                .line_height(px(13.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(theme.text)
                                .child(format!("{volume_pct}")),
                        ))
                        .when(content_visible, |card| card.child(
                            div()
                                .flex_shrink_0()
                                .w_full()
                                .opacity(content_t)
                                .h(px(slider_h))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(slider_h >= 8.0, |slider_container| slider_container.child(
                                    VerticalVolumeSlider {
                                        id: "volume-vertical-slider".into(),
                                        style: StyleRefinement::default(),
                                        value: volume as f32,
                                        interactive: content_t > 0.5,
                                        drag_state: self.volume_drag_state.clone(),
                                        on_event: Rc::new(RefCell::new(
                                            move |event: VerticalVolumeEvent, cx: &mut App| {
                                                let _ = weak_for_slider.update(cx, |this, cx| {
                                                    this.handle_volume_slider_event(event, cx);
                                                });
                                            },
                                        )),
                                    }
                                    .w(px(capsule.slider_width))
                                    .h_full(),
                                )),
                        ))
                        .child(div().flex_1())
                        .child(
                            RoundButton::new("volume-capsule-mute-button",capsule_w,geom.button_glyph_size,
                                volume_icon,theme.text,true,RoundStyle::flat(dark))
                                .on_mouse_down(MouseButton::Left, swallow_press)
                                .on_click(move |_, _, cx| {
                                    let _ = weak_for_capsule_mute.update(cx, |this, cx| {
                                        this.apply_optimistic_volume(volume_target, cx);
                                    });
                                })
                                .tooltip(build_tooltip(volume_mute_tooltip(display_volume <= 0.0))),
                        ),
                ))
            });

        // 5. 收起按钮（ListenFree 末位：仅 UI 层收起为 166×62 胶囊，不停播）
        // QML chevronDown +90° about (12,12) pre-rotated in the derived SVG.
        let collapse_button =
            island_round_button("floating-collapse-button",geom.button_size,geom.button_glyph_size,LISTENFREE_CHEVRON_LEFT,theme.text,true,theme)
                .tooltip(build_tooltip(tr!("COLLAPSE_PLAYER")))
                .on_click(move |_, _, cx| {
                    collapsed.update(cx, |v, cx| {
                        *v = true;
                        cx.notify();
                    });
                });

        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(geom.right_gap))
            .child(favorite_button)
            .child(mode_button)
            .child(queue_button)
            .child(volume_control)
            .child(collapse_button)
    }
}

/// 保留 Meliora 既有扩展入口（歌词面板 / 桌面歌词 / 沉浸模式 / ReplayGain）。
/// 宽/中屏平铺在进度行尾端；窄窗自动收进 `⋯` 弹层，避免挤占进度条或丢入口。
struct ExtrasControls {
    show_queue: Entity<bool>,
    show_lyrics: Entity<bool>,
    immersive: Entity<bool>,
    desktop_lyrics_cached: bool,
    rg_active_cached: bool,
    extras_open: bool,
    replaygain_button: Entity<ReplayGainButton>,
}

impl ExtrasControls {
    fn new(cx: &mut App, show_queue: Entity<bool>, show_lyrics: Entity<bool>) -> Entity<Self> {
        cx.new(|cx| {
            let immersive = cx.global::<Models>().immersive.clone();
            let settings = cx.global::<SettingsGlobal>().model.clone();
            let snapshot = settings.read(cx);
            let desktop_lyrics_cached = snapshot.interface.desktop_lyrics;
            let rg_active_cached = snapshot.playback.replaygain.mode != ReplayGainMode::Off;

            observe_notify(cx, &show_lyrics);
            observe_notify(cx, &immersive);
            cx.observe(&settings, |this: &mut Self, model, cx| {
                let s = model.read(cx);
                let next_desktop = s.interface.desktop_lyrics;
                let next_rg = s.playback.replaygain.mode != ReplayGainMode::Off;
                if next_desktop != this.desktop_lyrics_cached || next_rg != this.rg_active_cached {
                    this.desktop_lyrics_cached = next_desktop;
                    this.rg_active_cached = next_rg;
                    cx.notify();
                }
            })
            .detach();

            Self {
                show_queue,
                show_lyrics,
                immersive,
                desktop_lyrics_cached,
                rg_active_cached,
                extras_open: false,
                replaygain_button: ReplayGainButton::new(cx),
            }
        })
    }

    fn render_buttons(&self, cx: &Context<Self>) -> Div {
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let lyrics_active = *self.show_lyrics.read(cx);
        let immersive_active = *self.immersive.read(cx);
        let desktop_lyrics_active = self.desktop_lyrics_cached;
        let show_lyrics = self.show_lyrics.clone();
        let show_queue = self.show_queue.clone();

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                compact_extra_button(div().id("lyrics-button"), theme)
                    .child(icon(LYRICS).size(px(13.0)).text_color(if lyrics_active {
                        theme.playback_button_toggled
                    } else {
                        theme.text
                    }))
                    .on_mouse_down(MouseButton::Left, swallow_press)
                    .on_click(move |_, _, cx| {
                        let next = !*show_lyrics.read(cx);
                        show_lyrics.update(cx, |m, cx| {
                            *m = next;
                            cx.notify();
                        });
                        if next {
                            show_queue.update(cx, |m, cx| {
                                *m = false;
                                cx.notify();
                            });
                        }
                    })
                    .tooltip(build_tooltip(tr!("LYRICS"))),
            )
            .child(
                compact_extra_button(div().id("desktop-lyrics-button"), theme)
                    .child(
                        icon(MICROPHONE)
                            .size(px(13.0))
                            .text_color(if desktop_lyrics_active {
                                theme.playback_button_toggled
                            } else {
                                theme.text
                            }),
                    )
                    .on_mouse_down(MouseButton::Left, swallow_press)
                    .on_click(|_, _, cx| {
                        crate::ui::desktop_lyrics::toggle(cx);
                    })
                    .tooltip(build_tooltip(tr!("DESKTOP_LYRICS", "Desktop Lyrics"))),
            )
            .child(
                compact_extra_button(div().id("immersive-button"), theme)
                    .child(
                        icon(MAXIMIZE)
                            .size(px(13.0))
                            .text_color(if immersive_active {
                                theme.playback_button_toggled
                            } else {
                                theme.text
                            }),
                    )
                    .on_mouse_down(MouseButton::Left, swallow_press)
                    .on_click(|_, _, cx| {
                        let entering = !*cx.global::<Models>().immersive.read(cx);
                        crate::ui::immersive::set_immersive(entering, cx);
                    })
                    .tooltip(build_tooltip(tr!("IMMERSIVE_ENTER", "Immersive Mode"))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(self.replaygain_button.clone()),
            )
    }
}

impl Render for ExtrasControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = meliora_ui_core::canvas_background::glass_theme(cx);
        let geom = compute_expanded_geometry(
            window.viewport_size().width.into(),
            IslandExtrasPolicy::MelioraRetained,
        );

        if geom.extras_placement == IslandExtrasPlacement::Inline {
            self.extras_open = false;
            return div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().h(px(14.0)).w(px(1.0)).bg(theme.border_color))
                .child(self.render_buttons(cx));
        }

        let any_active = *self.show_lyrics.read(cx)
            || *self.immersive.read(cx)
            || self.desktop_lyrics_cached
            || self.rg_active_cached;
        let weak_toggle = cx.entity().downgrade();
        let weak_esc = cx.entity().downgrade();
        let extras_open = self.extras_open;

        div()
            .relative()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .on_action(move |_: &ClosePopover, _, cx| {
                let closed = weak_esc
                    .update(cx, |this, cx| {
                        if this.extras_open {
                            this.extras_open = false;
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !closed {
                    cx.propagate();
                }
            })
            .child(div().h(px(14.0)).w(px(1.0)).bg(theme.border_color))
            .child(
                compact_extra_button(div().id("island-extras-button"), theme)
                    .child(icon(DOTS_VERTICAL).size(px(13.0)).text_color(
                        if any_active || extras_open {
                            theme.playback_button_toggled
                        } else {
                            theme.text
                        },
                    ))
                    .tooltip(build_tooltip(tr!(
                        "MORE_CONTROLS",
                        "Lyrics, Immersive & ReplayGain"
                    )))
                    .on_mouse_down(MouseButton::Left, swallow_press)
                    .on_click(move |_, _, cx| {
                        let _ = weak_toggle.update(cx, |this, cx| {
                            this.extras_open = !this.extras_open;
                            cx.notify();
                        });
                    }),
            )
            .when(extras_open, |this| {
                this.child(deferred(
                    div()
                        .id("island-extras-popover")
                        .absolute()
                        .right(px(0.0))
                        .bottom(px(28.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(theme.radius_md))
                        .backdrop_filter(meliora_ui_core::glass::Material::Popover.filters())
                        .bg(meliora_ui_core::glass::Material::Popover.tint_color(theme.elevated_background))
                        .text_color(theme.text)
                        .border_1()
                        .border_color(theme.elevated_border_color)
                        .shadow_lg()
                        .occlude()
                        .on_any_mouse_down(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(self.render_buttons(cx)),
                ))
            })
    }
}

// --- 音量 tooltip（原先住在 ui/components/volume_tooltip.rs，已并入本文件）---

pub struct VolumeTooltip {
    volume: Entity<f64>,
}

impl VolumeTooltip {
    pub fn new(volume: Entity<f64>, cx: &mut Context<Self>) -> Self {
        observe_notify(cx, &volume);

        Self { volume }
    }
}

impl Render for VolumeTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let volume = *self.volume.read(cx);
        let percentage = (volume * 100.0).round() as i32;

        tooltip_container(theme, cx).child(format!("{}%", percentage))
    }
}

pub fn build_volume_tooltip(
    volume: Entity<f64>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_window, cx| cx.new(|cx| VolumeTooltip::new(volume.clone(), cx)).into()
}

#[cfg(test)]
mod tests {
    use super::listenfree_island_geometry::IslandLayoutTier;
    use super::*;

    #[::core::prelude::v1::test]
    fn progress_preserves_exact_time_and_repaints_on_visible_changes() {
        let mut view = ProgressDisplay::default();
        view.painted(240_000, 600.0);
        assert!(!view.observe(49, 0, true));
        assert!(!view.observe(249, 0, true));
        assert_eq!(view.position_ms, 249);
        assert!(view.observe(250, 0, true));
        view.painted(240_000, 600.0);
        assert!(view.observe(261, 1, true));
        assert!(view.observe(255, 1, true));
        assert!(view.observe(258, 1, false));
        view.painted(10_000, 500.0);
        assert!(!view.observe(277, 1, true));
        assert!(view.observe(278, 1, true));
        view.painted(0, 0.0);
        assert!(!view.observe(300, 1, true));
    }

    #[::core::prelude::v1::test]
    fn responsive_breakpoints_follow_qml_feasibility_bounds() {
        assert_eq!(
            compute_expanded_geometry(2560.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::QmlExact
        );
        assert_eq!(
            compute_expanded_geometry(1040.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::QmlExact
        );
        assert_eq!(
            compute_expanded_geometry(1039.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::QmlNarrow
        );
        assert_eq!(
            compute_expanded_geometry(800.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::QmlNarrow
        );
        assert_eq!(
            compute_expanded_geometry(626.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::QmlNarrow
        );
        assert_eq!(
            compute_expanded_geometry(625.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::FallbackCompact
        );
        assert_eq!(
            compute_expanded_geometry(480.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::FallbackCompact
        );
    }

    #[::core::prelude::v1::test]
    fn layout_never_overlaps_across_viewport_widths() {
        for width in [
            480.0_f32, 560.0, 625.0, 626.0, 640.0, 720.0, 800.0, 879.0, 880.0, 1000.0, 1040.0,
            1200.0, 1600.0, 2560.0,
        ] {
            let geom = compute_expanded_geometry(width, IslandExtrasPolicy::MelioraRetained);
            assert!(geom.cover.right() <= geom.track_info.x, "width={width}");
            assert!(geom.track_info.right() <= geom.transport.x, "width={width}");
            assert!(
                geom.transport.right() <= geom.right_group.x,
                "width={width}"
            );
            assert!(
                geom.right_group.right() <= geom.island_width,
                "width={width}"
            );
            assert!(geom.show_remaining_time, "width={width}");
            assert!(!geom.show_duration_label, "width={width}");
            if let Some(slot) = geom.extras_slot {
                assert!(
                    geom.active_remaining_time.right() <= slot.x,
                    "width={width}"
                );
                assert!(slot.right() <= geom.island_width, "width={width}");
            }
        }
    }

    #[::core::prelude::v1::test]
    fn layout_sanitizes_invalid_viewport_width() {
        let nan_geom = compute_expanded_geometry(f32::NAN, IslandExtrasPolicy::None);
        assert_eq!(nan_geom.tier, IslandLayoutTier::QmlExact);
        assert_eq!(nan_geom.island_width, 1012.0);
        let neg_geom = compute_expanded_geometry(-100.0, IslandExtrasPolicy::None);
        assert_eq!(neg_geom.tier, IslandLayoutTier::FallbackCompact);
        assert_eq!(neg_geom.island_width, 0.0);
    }

    #[::core::prelude::v1::test]
    fn shared_cover_follows_both_island_clocks_after_handoff() {
        for collapsing in [false, true] {
            let start = Instant::now();
            let handoff = start + Duration::from_millis(109);
            let mut shape = MotionValue::new(!collapsing);
            let mut cover = MotionValue::new(!collapsing);
            shape.update(start, collapsing, false, 280, Curve::Island);
            cover.update(start, collapsing, false, 280, Curve::CubicInOut);
            shape.advance(handoff, Curve::Island);
            cover.advance(handoff, Curve::CubicInOut);
            let frame = |w, h, s, c| {
                let g = compute_expanded_geometry(w, IslandExtrasPolicy::MelioraRetained);
                let pill = island_frame(g, s, c);
                let x = pill.edge_margin + 0.25;
                let y = h - pill.edge_margin - pill.height - 0.5;
                let surface = MorphFrame::new(x, y, pill.width, pill.height, pill.corner_radius);
                MorphSource {
                    surface,
                    dock_frame: surface,
                    cover: MorphFrame::new(x + pill.cover.x, y + pill.cover.y,
                        pill.cover.width, pill.cover.height, pill.cover_corner_radius),
                    viewport: (w, h), expanded: !collapsing, edge_margin: pill.edge_margin,
                    light_x: 0.25, light_started: start,
                }
            };
            let source = frame(1040., 709., shape.current(), cover.current());
            let anchor = DetailAnchor { source, shape, cover, shape_curve: Curve::Island };
            let first = anchor.sample(handoff, 1040., 709.);
            assert_eq!(first.surface, source.surface);
            assert_eq!(first.cover, source.cover);
            for (ms, w, h) in [(150, 1040., 709.), (280, 1280., 800.), (920, 2560., 1600.)] {
                let now = start + Duration::from_millis(ms);
                let expected = frame(w, h, shape.advance(now, Curve::Island), cover.advance(now, Curve::CubicInOut));
                let actual = anchor.sample(now, w, h);
                // Reversing on this frame must reuse the same sampled origin.
                let reverse = anchor.sample(now, w, h);
                assert_eq!(reverse.cover, actual.cover);
                assert_eq!(reverse.surface, actual.surface);
                assert_eq!(actual.viewport, (w, h));
                assert_eq!(actual.light_started, start);
                for (a, b) in [(actual.surface, expected.surface), (actual.cover, expected.cover)] {
                    assert!((a.x - b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001);
                    assert!((a.w - b.w).abs() < 0.001 && (a.h - b.h).abs() < 0.001);
                    assert_eq!(a.radius, b.radius);
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn vertical_volume_clamps_and_rejects_degenerate_bounds() {
        assert_eq!(normalized_vertical_volume(10.0, 10.0, 100.0), 1.0);
        assert_eq!(normalized_vertical_volume(60.0, 10.0, 100.0), 0.5);
        assert_eq!(normalized_vertical_volume(110.0, 10.0, 100.0), 0.0);
        assert_eq!(normalized_vertical_volume(-50.0, 10.0, 100.0), 1.0);
        assert_eq!(normalized_vertical_volume(200.0, 10.0, 100.0), 0.0);
        assert_eq!(normalized_vertical_volume(10.0, 10.0, 0.0), 0.0);
        assert_eq!(normalized_vertical_volume(f32::NAN, 10.0, 100.0), 0.0);
    }

    #[::core::prelude::v1::test]
    fn volume_handle_tracks_hover_press_release_and_reduced_motion() {
        let start = Instant::now();
        let mut state = VerticalVolumeDragState::new();
        assert_eq!(state.handle_motion(start, 150), (13.0, 7.0, 0.0, 0.0, false));
        state.hovered = true;
        let (w0, h0, _, _, active0) = state.handle_motion(start, 150);
        assert_eq!((w0, h0, active0), (13.0, 7.0, true));
        let hover = start + Duration::from_millis(150);
        assert_eq!(state.handle_motion(hover, 150), (15.0, 8.2, 1.0, 0.0, false));
        state.dragging = true;
        let (w1, h1, _, _, active1) = state.handle_motion(hover, 150);
        assert_eq!((w1, h1, active1), (15.0, 8.2, true));
        state.hovered = false;
        let drag = hover + Duration::from_millis(150);
        assert_eq!(state.handle_motion(drag, 150), (19.5, 11.0, 1.0, 1.0, false));
        state.dragging = false;
        let (w2, h2, _, _, active2) = state.handle_motion(drag, 150);
        assert_eq!((w2, h2, active2), (19.5, 11.0, true));
        assert_eq!(state.handle_motion(drag, 0), (13.0, 7.0, 0.0, 0.0, false));
    }

    #[::core::prelude::v1::test]
    fn wheel_volume_delta_uses_one_qml_step_for_lines_and_pixels() {
        for delta in [0.125, 1.0, 3.0, 120.0, 240.0] {
            assert_eq!(wheel_volume_delta(delta), 0.04);
            assert_eq!(wheel_volume_delta(-delta), -0.04);
        }
        for delta in [0.0, -0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(wheel_volume_delta(delta), 0.0);
        }
    }

    #[::core::prelude::v1::test]
    fn fast_move_coalesces_to_single_trailing_commit_without_release_replay() {
        let interval = Duration::from_millis(33);
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(interval);

        assert_eq!(
            throttle.begin_drag(0.87, t0),
            VolumeThrottleAction::EmitNow {
                value: 0.87,
                cancel_timer: false,
            }
        );

        let (generation, delay) = match throttle.on_drag_move(0.60, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some(scheduled),
            } => scheduled,
            other => panic!("expected first fast move to arm trailing timer, got {other:?}"),
        };
        assert_eq!(delay, Duration::from_millis(28));

        // 同一节流窗口内后续快移只合并最新值，不新建任务。
        assert_eq!(
            throttle.on_drag_move(0.45, t0 + Duration::from_millis(10)),
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: None,
            }
        );
        assert_eq!(
            throttle.on_drag_move(0.36, t0 + Duration::from_millis(15)),
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: None,
            }
        );
        assert_eq!(throttle.generation(), generation);

        // 定时器提前唤醒时继续等待剩余窗口。
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(30)),
            VolumeTimerOutcome::WaitRemaining(Duration::from_millis(3))
        );
        // 到期时提交合并后的最新值 0.36（远早于 400ms 松手）。
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(33)),
            VolumeTimerOutcome::Emit(0.36)
        );
        // 停住 400ms 后松手不再重复回放 0.36，旧代号唤醒也不再发射。
        assert_eq!(
            throttle.finish_drag(0.36, t0 + Duration::from_millis(400)),
            VolumeThrottleAction::None
        );
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(410)),
            VolumeTimerOutcome::Cancel
        );
    }

    #[::core::prelude::v1::test]
    fn release_before_trailing_deadline_flushes_once_and_invalidates_timer() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        assert_eq!(
            throttle.begin_drag(0.87, t0),
            VolumeThrottleAction::EmitNow {
                value: 0.87,
                cancel_timer: false,
            }
        );
        let generation = match throttle.on_drag_move(0.36, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected armed timer, got {other:?}"),
        };

        assert_eq!(
            throttle.finish_drag(0.36, t0 + Duration::from_millis(15)),
            VolumeThrottleAction::EmitNow {
                value: 0.36,
                cancel_timer: true,
            }
        );
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(33)),
            VolumeTimerOutcome::Cancel
        );
        assert_eq!(
            throttle.finish_drag(0.36, t0 + Duration::from_millis(50)),
            VolumeThrottleAction::None
        );
    }

    #[::core::prelude::v1::test]
    fn cancel_discards_pending_value_and_blocks_stale_timer_and_release() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        throttle.begin_drag(0.87, t0);
        let generation = match throttle.on_drag_move(0.36, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected armed timer, got {other:?}"),
        };

        assert!(throttle.cancel());
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(40)),
            VolumeTimerOutcome::Cancel
        );
        assert_eq!(
            throttle.finish_drag(0.36, t0 + Duration::from_millis(50)),
            VolumeThrottleAction::None
        );
    }

    #[::core::prelude::v1::test]
    fn drag_back_to_last_emitted_cancels_pending_timer() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        throttle.begin_drag(0.87, t0);
        let generation = match throttle.on_drag_move(0.36, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected armed timer, got {other:?}"),
        };

        assert_eq!(
            throttle.on_drag_move(0.87, t0 + Duration::from_millis(12)),
            VolumeThrottleAction::CancelTimer
        );
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(33)),
            VolumeTimerOutcome::Cancel
        );
        assert_eq!(
            throttle.finish_drag(0.87, t0 + Duration::from_millis(40)),
            VolumeThrottleAction::None
        );
    }

    #[::core::prelude::v1::test]
    fn move_past_interval_emits_immediately_and_replaces_stale_timer() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        throttle.begin_drag(0.87, t0);
        let gen1 = match throttle.on_drag_move(0.36, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected armed timer, got {other:?}"),
        };

        assert_eq!(
            throttle.on_drag_move(0.50, t0 + Duration::from_millis(40)),
            VolumeThrottleAction::EmitNow {
                value: 0.50,
                cancel_timer: true,
            }
        );
        assert_eq!(
            throttle.on_trailing_timer(gen1, t0 + Duration::from_millis(45)),
            VolumeTimerOutcome::Cancel
        );

        let (gen2, delay) = match throttle.on_drag_move(0.20, t0 + Duration::from_millis(50)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some(scheduled),
            } => scheduled,
            other => panic!("expected new trailing timer, got {other:?}"),
        };
        assert_ne!(gen2, gen1);
        assert_eq!(delay, Duration::from_millis(23));
        assert_eq!(
            throttle.on_trailing_timer(gen2, t0 + Duration::from_millis(73)),
            VolumeTimerOutcome::Emit(0.20)
        );
    }

    #[::core::prelude::v1::test]
    fn click_without_move_does_not_replay_and_new_drag_ignores_old_generation() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        assert_eq!(
            throttle.begin_drag(0.87, t0),
            VolumeThrottleAction::EmitNow {
                value: 0.87,
                cancel_timer: false,
            }
        );
        assert_eq!(
            throttle.finish_drag(0.87, t0 + Duration::from_millis(10)),
            VolumeThrottleAction::None
        );

        throttle.begin_drag(0.87, t0 + Duration::from_millis(20));
        let stale_gen = match throttle.on_drag_move(0.36, t0 + Duration::from_millis(25)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected armed timer, got {other:?}"),
        };
        assert!(throttle.cancel());
        assert_eq!(
            throttle.begin_drag(0.50, t0 + Duration::from_millis(30)),
            VolumeThrottleAction::EmitNow {
                value: 0.50,
                cancel_timer: false,
            }
        );
        assert_eq!(
            throttle.on_trailing_timer(stale_gen, t0 + Duration::from_millis(70)),
            VolumeTimerOutcome::Cancel
        );
    }

    #[::core::prelude::v1::test]
    fn throttle_sanitizes_non_finite_and_out_of_range_values() {
        let t0 = Instant::now();
        let mut throttle = VolumeCommitThrottle::new(Duration::from_millis(33));

        assert_eq!(
            throttle.begin_drag(1.5, t0),
            VolumeThrottleAction::EmitNow {
                value: 1.0,
                cancel_timer: false,
            }
        );
        assert_eq!(
            throttle.on_drag_move(f32::NAN, t0 + Duration::from_millis(5)),
            VolumeThrottleAction::None
        );
        let generation = match throttle.on_drag_move(-0.2, t0 + Duration::from_millis(5)) {
            VolumeThrottleAction::CoalesceTrailing {
                schedule_after: Some((generation, _)),
            } => generation,
            other => panic!("expected clamped trailing timer, got {other:?}"),
        };
        assert_eq!(
            throttle.on_trailing_timer(generation, t0 + Duration::from_millis(33)),
            VolumeTimerOutcome::Emit(0.0)
        );
    }

    #[::core::prelude::v1::test]
    fn volume_escape_observer_only_accepts_plain_unhandled_escape_in_allowed_context() {
        assert!(is_plain_escape_key("escape", false));
        assert!(!is_plain_escape_key("escape", true));
        assert!(!is_plain_escape_key("enter", false));

        assert!(should_dismiss_volume_on_observed_escape(
            "escape", false, false, false
        ));
        assert!(!should_dismiss_volume_on_observed_escape(
            "escape", true, false, false
        ));
        assert!(!should_dismiss_volume_on_observed_escape(
            "escape", false, true, false
        ));
        assert!(!should_dismiss_volume_on_observed_escape(
            "escape", false, false, true
        ));
        assert!(!should_dismiss_volume_on_observed_escape(
            "space", false, false, false
        ));

        for blocked in [
            "SettingsWindow",
            "EqualizerView",
            "Immersive",
            "Dropdown",
            "TextInput",
        ] {
            assert!(
                VOLUME_ESCAPE_BLOCKED_CONTEXTS.contains(&blocked),
                "expected {blocked} to block volume Escape"
            );
        }
        assert!(!VOLUME_ESCAPE_BLOCKED_CONTEXTS.contains(&"app"));
        assert!(!VOLUME_ESCAPE_BLOCKED_CONTEXTS.contains(&"Library"));
    }

    #[::core::prelude::v1::test]
    fn volume_escape_guard_checks_window_visibility_collapse_immersive_and_modal() {
        assert!(can_dismiss_volume_capsule(true, true, false, false, false));
        assert!(!can_dismiss_volume_capsule(
            false, true, false, false, false
        ));
        assert!(!can_dismiss_volume_capsule(
            true, false, false, false, false
        ));
        assert!(!can_dismiss_volume_capsule(true, true, true, false, false));
        assert!(!can_dismiss_volume_capsule(true, true, false, true, false));
        assert!(!can_dismiss_volume_capsule(true, true, false, false, true));
    }

    #[::core::prelude::v1::test]
    fn listenfree_volume_icon_matches_qml_thresholds() {
        assert_eq!(listenfree_volume_icon(f64::NAN), LISTENFREE_VOLUME_0);
        assert_eq!(
            listenfree_volume_icon(f64::NEG_INFINITY),
            LISTENFREE_VOLUME_0
        );
        assert_eq!(listenfree_volume_icon(-0.2), LISTENFREE_VOLUME_0);
        assert_eq!(listenfree_volume_icon(0.0), LISTENFREE_VOLUME_0);
        assert_eq!(listenfree_volume_icon(0.001), LISTENFREE_VOLUME_1);
        assert_eq!(listenfree_volume_icon(0.25), LISTENFREE_VOLUME_1);
        assert_eq!(listenfree_volume_icon(0.499), LISTENFREE_VOLUME_1);
        assert_eq!(listenfree_volume_icon(0.5), LISTENFREE_VOLUME_2);
        assert_eq!(listenfree_volume_icon(0.75), LISTENFREE_VOLUME_2);
        assert_eq!(listenfree_volume_icon(1.0), LISTENFREE_VOLUME_2);
        assert_eq!(listenfree_volume_icon(1.2), LISTENFREE_VOLUME_2);

        for pct in 0..=100 {
            let v = pct as f64 / 100.0;
            // QML: FloatingPlayer volumeLevel clamped by IconGlyph Math.min(2, Math.max(0, level))
            let expected = if v <= 0.0 {
                LISTENFREE_VOLUME_0
            } else {
                let rounded = (v * 3.0 + 0.5).floor() as i32;
                match rounded.clamp(1, 2) {
                    1 => LISTENFREE_VOLUME_1,
                    _ => LISTENFREE_VOLUME_2,
                }
            };
            assert_eq!(listenfree_volume_icon(v), expected, "pct={pct}");
        }
    }

    #[::core::prelude::v1::test]
    fn listenfree_chevron_assets_match_qml_cardinal_paths() {
        // The down vector (5,9)→(12,16)→(19,9) rotated about (12,12)
        // becomes (15,5)→(8,12)→(15,19) and (9,19)→(16,12)→(9,5).
        let left = include_str!("../../assets/icons/listenfree-chevronLeft.svg");
        let right = include_str!("../../assets/icons/listenfree-chevronRight.svg");
        assert!(left.contains(r#"d="m15 5-7 7 7 7""#));
        assert!(right.contains(r#"d="m9 5 7 7-7 7""#));
        assert_ne!(LISTENFREE_CHEVRON_LEFT, LISTENFREE_CHEVRON_RIGHT);
    }

    #[::core::prelude::v1::test]
    fn display_volume_tracks_drag_and_echo_grace_smoothly() {
        let t0 = Instant::now();
        let mut drag = VerticalVolumeDragState::new();
        assert_eq!(resolve_display_volume(0.65, &drag, t0), 0.65);

        // During drag, UI text/icon immediately track drag_value instead of throttled backend prop.
        drag.dragging = true;
        drag.drag_value = 0.22;
        assert_eq!(resolve_display_volume(0.65, &drag, t0), 0.22);

        // Immediately after release, keep drag_value while backend echo is still catching up.
        drag.dragging = false;
        drag.released_at = Some(t0);
        assert_eq!(
            resolve_display_volume(0.65, &drag, t0 + Duration::from_millis(120)),
            0.22
        );
        // Once backend catches up within epsilon, display tracks backend prop.
        assert_eq!(
            resolve_display_volume(0.222, &drag, t0 + Duration::from_millis(150)),
            0.222
        );
        // After echo grace expires, display falls back to authoritative backend prop.
        assert_eq!(
            resolve_display_volume(0.65, &drag, t0 + VOLUME_ECHO_GRACE + Duration::from_millis(1)),
            0.65
        );
        assert_eq!(resolve_display_volume(f32::NAN, &VerticalVolumeDragState::new(), t0), 0.0);
    }

    #[::core::prelude::v1::test]
    fn volume_wheel_scroll_lines_step_once_and_pixels_accumulate() {
        let mut debt = 0.0;
        assert_eq!(
            volume_wheel_delta_from_scroll(ScrollDelta::Lines(point(0.0, 3.0)), &mut debt),
            VOLUME_WHEEL_STEP
        );
        assert_eq!(debt, 0.0);
        assert_eq!(
            volume_wheel_delta_from_scroll(ScrollDelta::Lines(point(0.0, -3.0)), &mut debt),
            -VOLUME_WHEEL_STEP
        );
        assert_eq!(
            volume_wheel_delta_from_scroll(ScrollDelta::Pixels(point(px(0.0), px(10.0))), &mut debt),
            0.0
        );
        assert_eq!(
            volume_wheel_delta_from_scroll(ScrollDelta::Pixels(point(px(0.0), px(16.0))), &mut debt),
            VOLUME_WHEEL_STEP
        );
        assert_eq!(
            volume_wheel_delta_from_scroll(ScrollDelta::Lines(point(0.0, -1.0)), &mut debt),
            -VOLUME_WHEEL_STEP
        );
        assert_eq!(debt, 0.0);
    }
}
