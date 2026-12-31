//! LyricsPanel.qml:434–470. Timed lines keep the same Flow even at zero
//! focus. Shape at one font size; apply the scale spring only when painting.
use super::{karaoke, lrc::LrcLine, lyric_flow_align, original_presentation::LyricAlignment};
use super::{lyric_text_align, original_presentation::LYRIC_ROW_LINE_SPACING_PX};
use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Point, Rgba, Styled, Window, div, point, px,
};
use gpui::{FontWeight, prelude::FluentBuilder, relative};
use meliora_settings::interface::LyricDisplayOptions;
use std::{cell::Cell, rc::Rc};

pub(crate) struct Sweep {
    pub position: f64,
    pub foreground: Rgba,
    pub halo_color: Option<Rgba>,
    pub focus: f32,
    pub animation: bool,
    pub karaoke: bool,
}

/// GPUI replaces nested glyph transforms. Compose the row transform with
/// sustained-note motion once, for both halo and ink. Shader sweeps use
/// glyph-local coordinates and already travel with the transformed quad.
#[derive(Clone)]
pub(super) struct Zoom {
    scale: f32,
    pivot: Rc<Cell<Point<Pixels>>>,
}
impl Zoom {
    pub fn compose(
        &self,
        center: Point<Pixels>,
        scale: f32,
        shift: Point<Pixels>,
    ) -> (f32, Point<Pixels>) {
        let p = self.pivot.get();
        let s = self.scale;
        (
            s * scale,
            point(
                shift.x * s + (center.x - p.x) * (s - 1.0),
                shift.y * s + (center.y - p.y) * (s - 1.0),
            ),
        )
    }
}

/// Main text, translation and romanization form one measured group. The
/// secondary gap occurs only once, even if the user reverses the order.
pub(crate) struct Group {
    pub options: LyricDisplayOptions,
    pub alignment: &'static str,
    pub duet: bool,
    pub scale: f32,
    pub blur: f32,
    pub color: Rgba,
    pub secondary: Rgba,
    pub sweep: Option<Sweep>,
}

impl Group {
    pub fn render(self, line: &LrcLine) -> Div {
        let options = self.options;
        let alignment = self.alignment;
        let secondary_size = options.secondary_size();
        let secondary =
            options.secondary_lines(line.translation.as_ref(), line.romanization.as_ref());
        lyric_text_align(div(), alignment)
            .when(self.duet, |d| d.max_w(relative(0.86)))
            .when(!self.duet, |d| d.w_full())
            .when(self.blur > 0.008, |d| d.blur(px(self.blur)))
            .flex()
            .flex_col()
            .child(primary_line(
                line,
                alignment,
                self.scale,
                options.word_timing,
                self.color,
                self.sweep,
            ))
            .children(
                secondary
                    .into_iter()
                    .flatten()
                    .filter(|text| !text.trim().is_empty())
                    .enumerate()
                    .map(|(index, text)| {
                        lyric_text_align(div(), alignment)
                            .w_full()
                            .mt(px(if index == 0 {
                                LYRIC_ROW_LINE_SPACING_PX
                            } else {
                                0.0
                            }))
                            .text_size(px(secondary_size))
                            .line_height(px((secondary_size * 1.28).round()))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(self.secondary)
                            .child(text.clone())
                    }),
            )
    }
}

fn primary_line(
    line: &LrcLine,
    alignment: &str,
    scale: f32,
    timed: bool,
    color: Rgba,
    sweep: Option<Sweep>,
) -> AnyElement {
    let timed = timed && !line.words.is_empty();
    let scaled = (scale - 1.0).abs() > 0.00001;
    // Only an animated word can override the outer glyph transform.
    let zoom = (scaled && timed && sweep.is_some()).then(|| Zoom {
        scale,
        pivot: Rc::new(Cell::new(point(px(0.), px(0.)))),
    });
    let content = if timed {
        lyric_flow_align(div(), alignment)
            .w_full()
            .flex()
            .flex_wrap()
            .children(karaoke::word_elements(
                &line.words,
                color,
                sweep,
                zoom.clone(),
            ))
    } else {
        div().w_full().child(line.text.clone())
    };
    if !scaled {
        return content.into_any_element();
    }
    Primary {
        content,
        scale,
        zoom,
        origin: LyricAlignment::parse_lossy(alignment).transform_origin_x_ratio(),
    }
    .into_any_element()
}

struct Primary {
    content: Div,
    scale: f32,
    origin: f32,
    zoom: Option<Zoom>,
}

impl IntoElement for Primary {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Primary {
    type RequestLayoutState = <Div as Element>::RequestLayoutState;
    type PrepaintState = <Div as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.content.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.content
            .prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let pivot = point(
            bounds.left() + bounds.size.width * self.origin,
            bounds.center().y,
        );
        if let Some(zoom) = &self.zoom {
            zoom.pivot.set(pivot);
        }
        window.with_glyph_geometry(pivot, self.scale, point(px(0.), px(0.)), |window| {
            self.content
                .paint(id, inspector, bounds, layout, prepaint, window, cx);
        });
    }
}
