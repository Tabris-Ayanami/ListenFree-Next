//! NowPlayingPage.qml:478–501 uses LyricsPanel.qml:346–348, 386–403.
//! Fade the whole row as its spring carries it across either viewport edge.
//! Do this in paint: ListState is still laying out its variable-height rows
//! when the virtual-list callback runs, and the last frame may be stale.

use crate::ui::lyrics::row_stagger::row_spacing;
use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, ListState, ParentElement, Pixels, Styled, Window, div,
};

pub(super) fn wrap_row(
    index: usize,
    count: usize,
    offset: Pixels,
    row: AnyElement,
    list: &ListState,
    font_size: f32,
) -> AnyElement {
    // Keep the same two layout nodes as row_stagger::wrap_lyric_row. The
    // 18 px gap belongs to the list, not to the row's center calculation.
    div()
        .w_full()
        .pb(row_spacing(index, count))
        .child(FadingRow {
            content: div().relative().top(offset).w_full().child(row),
            list: list.clone(),
            font_size,
        })
        .into_any_element()
}

fn edge_opacity(row: Bounds<Pixels>, viewport: Bounds<Pixels>, font_size: f32) -> f32 {
    let height = row.size.height.as_f32();
    let center = (row.top() - viewport.top()).as_f32() + height * 0.5;
    let nearest = center.min(viewport.size.height.as_f32() - center);
    ((nearest + height * 0.2) / (font_size * 2.5).max(1.0)).clamp(0.0, 1.0)
}

struct FadingRow {
    content: Div,
    list: ListState,
    font_size: f32,
}

impl IntoElement for FadingRow {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for FadingRow {
    type RequestLayoutState = <Div as Element>::RequestLayoutState;
    type PrepaintState = <Div as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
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
        // The list has committed its current viewport. The translated Div
        // already includes the per-row spring offset. Its ordinary opacity
        // multiplies word sweeps, secondary text and blur without a mask.
        let alpha = edge_opacity(bounds, self.list.viewport_bounds(), self.font_size);
        self.content.style().opacity = Some(alpha);
        self.content
            .paint(id, inspector, bounds, layout, prepaint, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    fn rect(y: f32, h: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(40.), px(y)),
            size: size(px(480.), px(h)),
        }
    }

    #[test]
    fn lyric_edges_are_symmetric_and_follow_the_translated_row() {
        for (top, height) in [(0., 580.), (150.5, 382.), (320., 1100.)] {
            let viewport = rect(top, height);
            let mut previous = 0.;
            for dy in -60..=60 {
                let y = dy as f32;
                let upper = edge_opacity(rect(top + y, 72.), viewport, 28.);
                let lower = edge_opacity(rect(top + height - y - 72., 72.), viewport, 28.);
                assert_eq!(upper, lower);
                assert!(upper >= previous && upper <= 1.);
                previous = upper;
            }
            assert_eq!(previous, 1.);
            assert_eq!(edge_opacity(rect(top - 60., 72.), viewport, 28.), 0.);
            assert!((edge_opacity(rect(top, 72.), viewport, 28.) - 0.72).abs() < 1e-6);
        }
    }

    #[test]
    fn lyric_edges_use_actual_wrapped_height_and_unscaled_setting() {
        let viewport = rect(100., 500.);
        // Same center at the upper edge, but the second row has translations.
        let single = rect(64., 72.);
        let wrapped = rect(40., 120.);
        let narrow = edge_opacity(single, viewport, 24.);
        assert!((narrow - 0.24).abs() < 1e-6);
        assert!((edge_opacity(wrapped, viewport, 24.) - 0.4).abs() < 1e-6);
        assert!((edge_opacity(single, viewport, 48.) - narrow * 0.5).abs() < 1e-6);
        assert_eq!(edge_opacity(rect(290., 120.), viewport, 48.), 1.);
    }
}
