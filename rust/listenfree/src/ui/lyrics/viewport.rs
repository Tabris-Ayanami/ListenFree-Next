//! Native GPUI adapter for the shared lyric sheet. Root layout fixes the
//! line width; prepaint measures whole groups before publishing any position.
use std::{cell::RefCell, rc::Rc, time::Instant};

use super::{
    lrc::LrcLine,
    original_presentation::{LyricLineAnchor, WHEEL_ANGLE_STEP_PX},
    presentation_motion::scroll_params_for_style,
    sheet::{Frame, Sheet},
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, ScrollDelta, Style, Window, point, px,
    relative, size,
};
use meliora_settings::interface::LyricDisplayOptions;

#[derive(Default)]
struct State {
    sheet: Sheet,
    width: f32,
    dpi: f32,
    font: Option<gpui::Font>,
    duet: Option<bool>,
    options: Option<LyricDisplayOptions>,
}

#[derive(Clone, Default)]
pub(crate) struct LyricViewport(Rc<RefCell<State>>);

pub(crate) struct Playback<'a> {
    pub lines: &'a [LrcLine],
    pub focus: Option<usize>,
    pub position_ms: u64,
    pub playing: bool,
    pub interlude: Option<usize>,
    pub options: LyricDisplayOptions,
    pub now: Instant,
}

impl LyricViewport {
    pub fn reset(&self) {
        *self.0.borrow_mut() = State::default();
    }
    pub fn invalidate(&self) {
        let mut state = self.0.borrow_mut();
        state.duet = None;
        state.sheet.invalidate_metrics();
    }
    pub fn seek(&self) {
        self.0.borrow_mut().sheet.seek();
    }
    pub fn resume(&self) {
        self.0.borrow_mut().sheet.resume();
    }
    pub fn has_duet(&self, lines: &[LrcLine]) -> bool {
        *self
            .0
            .borrow_mut()
            .duet
            .get_or_insert_with(|| lines.iter().any(|line| line.is_duet))
    }
    pub fn width(&self) -> f32 {
        self.0.borrow().width
    }
    pub fn scroll(&self, delta: ScrollDelta) {
        // Windows defaults to three lines per wheel notch. Keep high-resolution
        // touchpad deltas in native logical pixels.
        let dy = delta.pixel_delta(px(WHEEL_ANGLE_STEP_PX / 3.0)).y.as_f32();
        self.0
            .borrow_mut()
            .sheet
            .scroll(dy as f64, matches!(delta, ScrollDelta::Pixels(_)));
    }

    pub fn element(
        &self,
        playback: Playback<'_>,
        cx: &App,
        draw: impl FnMut(usize, f32, Bounds<Pixels>, &App) -> AnyElement + 'static,
    ) -> AnyElement {
        let style = crate::ui::util::motion_style(cx);
        let options = playback.options;
        let focus = playback.focus.filter(|&i| i < playback.lines.len());
        let params = scroll_params_for_style(
            Some(playback.lines),
            focus,
            playback.position_ms,
            self.0.borrow().sheet.seeking(),
            style,
        );
        View {
            viewport: self.clone(),
            options,
            frame: Frame {
                count: playback.lines.len(),
                focus,
                params,
                height: 0.0,
                ratio: LyricLineAnchor::parse_lossy(options.anchor).ratio() as f64,
                bright: style.is_bright(),
                spring: options.spring_scrolling,
                animate: !crate::ui::util::reduced_motion_enabled(cx),
                scale: options.scale_enabled && playback.playing,
                interlude: playback.interlude,
                now: playback.now,
            },
            draw: Box::new(draw),
        }
        .into_any_element()
    }
}

type RenderGroup = dyn FnMut(usize, f32, Bounds<Pixels>, &App) -> AnyElement;

struct View {
    viewport: LyricViewport,
    options: LyricDisplayOptions,
    frame: Frame,
    draw: Box<RenderGroup>,
}

impl IntoElement for View {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for View {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size = size(relative(1.).into(), relative(1.).into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return Vec::new();
        }
        let mut state = self.viewport.0.borrow_mut();
        let next = self.options;
        let font = window.text_style().font();
        // Changes to color, blur, scale, motion and anchor do not affect wrap.
        if state.font.as_ref() != Some(&font)
            || state.width != bounds.size.width.as_f32()
            || state.dpi != window.scale_factor()
            || state.options.is_none_or(|o| {
                o.text_size_px != next.text_size_px
                    || o.translation != next.translation
                    || o.romanization != next.romanization
                    || o.word_timing != next.word_timing
                    || o.chinese_conversion != next.chinese_conversion
            })
        {
            state.sheet.invalidate_metrics();
        }
        state.width = bounds.size.width.as_f32();
        state.font = Some(font);
        state.dpi = window.scale_factor();
        state.options = Some(next);
        self.frame.height = bounds.size.height.as_f32() as f64;
        let available = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::MaxContent,
        );
        let mut measured = Vec::new();
        state.sheet.layout(self.frame, |index, scale| {
            let mut group = (self.draw)(index, scale, bounds, cx);
            let h = group.layout_as_root(available, window, cx).height;
            measured.push((index, scale, group));
            h.as_f32()
        });
        let mut paint = Vec::with_capacity(12);
        for (index, y, scale) in state.sheet.visible() {
            let mut group = if let Some(slot) = measured
                .iter()
                .position(|(i, s, _)| *i == index && *s == scale)
            {
                measured.swap_remove(slot).2
            } else {
                let mut group = (self.draw)(index, scale, bounds, cx);
                group.layout_as_root(available, window, cx);
                group
            };
            // Prepaint and hit-testing share the spring's actual screen Y.
            group.prepaint_at(
                point(bounds.left(), window.pixel_snap(bounds.top() + px(y))),
                window,
                cx,
            );
            paint.push(group);
        }
        paint
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        groups: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for group in groups.iter_mut() {
            group.paint(window, cx);
        }
        if !groups.is_empty() && self.viewport.0.borrow().sheet.active() {
            window.request_animation_frame();
        }
    }
}
