//! Original lyric row-by-row target delay on top of GPUI's virtual list.
//! The list still owns measurement and hit testing. Each measured row gets
//! a relative Y offset = displayed common list scroll - its own spring scroll,
//! preserving layout and stable song/line identities.
//! ListenFree-desktop@09e69cfe LyricsPanel.qml:197–213, 335–387.
use std::time::{Duration, Instant};

use gpui::{AnyElement, IntoElement, ListState, ParentElement, Pixels, Styled, div, px};

use super::{
    original_presentation::{LyricSpringParams, LyricSpringState},
    presentation_motion::{lyric_index_from_virtual, virtual_lyric_count},
};

pub(crate) const ROW_MIN_HEIGHT: f32 = 72.0;
pub(crate) const ROW_VERTICAL_PAD: f32 = 14.0;
pub(crate) const ROW_RADIUS: f32 = 16.0;
pub(crate) const ROW_SPACING: f32 = 18.0;

pub(crate) fn row_spacing(index: usize, count: usize) -> Pixels {
    px(if index + 1 < count { ROW_SPACING } else { 0.0 })
}
/// The wrapper reserves the original spacing; only its child moves. Relative
/// layout keeps translated hit targets aligned with the visible lyric.
pub(crate) fn wrap_lyric_row(
    index: usize,
    count: usize,
    offset: Pixels,
    child: AnyElement,
) -> AnyElement {
    div()
        .w_full()
        .pb(row_spacing(index, count))
        .child(div().relative().top(offset).w_full().child(child))
        .into_any_element()
}

#[derive(Clone, Copy, Debug)]
struct PendingTarget {
    due: Instant,
    value: f64,
    params: LyricSpringParams,
}
#[derive(Clone, Copy, Debug)]
struct RowSpring {
    index: usize,
    spring: LyricSpringState,
    pending: Option<PendingTarget>,
}

#[derive(Default)]
pub(crate) struct StaggeredRows {
    rows: Vec<RowSpring>,
    last: Option<Instant>,
    common_top: f64,
}

impl StaggeredRows {
    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.last = None;
        self.common_top = 0.0;
    }

    pub(crate) fn active(&self) -> bool {
        self.rows
            .iter()
            .any(|r| r.pending.is_some() || r.spring.running())
    }

    pub(crate) fn offset(&self, virtual_index: usize) -> Pixels {
        self.rows
            .iter()
            .find(|r| r.index == virtual_index)
            .map_or(px(0.0), |r| {
                px((self.common_top - r.spring.value()).round() as f32)
            })
    }

    /// Schedule only measured candidates, at most one bounded visible window.
    /// Existing trajectories keep their velocity on restart, even if their
    /// old delay has not yet fired.
    pub(crate) fn retarget(
        &mut self,
        base: LyricSpringState,
        common_top: f64,
        target: f64,
        params: LyricSpringParams,
        candidates: &[(usize, f64)],
        stagger: bool,
        now: Instant,
    ) {
        self.last = Some(now);
        self.common_top = common_top;
        if stagger {
            self.rows
                .retain(|row| candidates.iter().any(|&(i, _)| i == row.index));
            for &(index, delay_ms) in candidates {
                let Some(delay) = Duration::try_from_secs_f64((delay_ms.max(0.0)) / 1000.0).ok()
                else {
                    continue;
                };
                let row = if let Some(existing) = self.rows.iter_mut().find(|r| r.index == index) {
                    existing
                } else {
                    self.rows.push(RowSpring {
                        index,
                        spring: base,
                        pending: None,
                    });
                    self.rows.last_mut().expect("pushed row")
                };
                if delay.is_zero() {
                    row.pending = None;
                    row.spring.retarget(target, params);
                } else {
                    row.pending = now.checked_add(delay).map(|due| PendingTarget {
                        due,
                        value: target,
                        params,
                    });
                }
            }
        } else {
            // Seek or geometry retarget: eliminate pending delays while
            // retaining in-flight row velocity and position.
            for row in &mut self.rows {
                row.pending = None;
                row.spring.retarget(target, params);
            }
        }
    }

    pub(crate) fn advance(&mut self, common_top: f64, now: Instant) -> bool {
        let previous = self.last.replace(now).unwrap_or(now);
        let common_changed = (common_top - self.common_top).abs() > 0.001 && !self.rows.is_empty();
        self.common_top = common_top;
        let mut changed = common_changed;
        for row in &mut self.rows {
            if let Some(pending) = row.pending
                && pending.due <= now
            {
                // Integrate the existing motion exactly to the release instant,
                // then retarget and advance the remaining fraction of this frame.
                let due = pending.due.max(previous);
                row.spring
                    .advance(due.saturating_duration_since(previous).as_secs_f64());
                row.pending = None;
                row.spring.retarget(pending.value, pending.params);
                row.spring
                    .advance(now.saturating_duration_since(due).as_secs_f64());
                changed = true;
            } else {
                changed |= row
                    .spring
                    .advance(now.saturating_duration_since(previous).as_secs_f64());
            }
        }
        changed
    }

    pub(crate) fn clear_if_settled(&mut self, common_running: bool) -> bool {
        if !common_running && !self.active() && !self.rows.is_empty() {
            let changed = self
                .rows
                .iter()
                .any(|r| (self.common_top - r.spring.value()).abs() > 0.1);
            self.clear();
            changed
        } else {
            false
        }
    }
}

/// AMLL-calibrated fluid row-cascade stagger delay. Slightly tighter and capped
/// compared to the unbounded QML accumulation so visible lines ripple together
/// like Apple Music / AMLL without distant rows lagging far behind.
pub(crate) fn compute_fluid_stagger_delay_ms(
    first_visible_line: usize,
    focus_line_index: Option<usize>,
    row_index: usize,
    bright: bool,
) -> f64 {
    if row_index <= first_visible_line {
        return 0.0;
    }
    let initial_step = if bright { 30.0 } else { 42.0 };
    let decay = if bright { 1.07 } else { 1.06 };
    let max_delay = if bright { 240.0 } else { 360.0 };
    let before_end = match focus_line_index {
        Some(focus) => focus.min(row_index),
        None => first_visible_line,
    };
    let before_count = before_end.saturating_sub(first_visible_line);
    let mut delay_ms = (before_count as f64) * initial_step;
    let after_start = first_visible_line.max(before_end);
    let after_count = row_index.saturating_sub(after_start);
    let mut step = initial_step;
    for _ in 0..after_count.min(128) {
        delay_ms += step;
        step /= decay;
        if delay_ms >= max_delay {
            return max_delay;
        }
    }
    delay_ms.min(max_delay)
}

/// Reconstruct the first intersecting line at the requested target from actual
/// already measured list geometry. Include current/target near rows only, not
/// the whole lyric sheet; newly created far delegates simply follow the list.
pub(crate) fn measured_schedule(
    state: &ListState,
    count: usize,
    current: Option<usize>,
    from: f64,
    target: f64,
    bright: bool,
) -> Vec<(usize, f64)> {
    let viewport = state.viewport_bounds();
    if viewport.size.height <= px(0.0) || count == 0 {
        return Vec::new();
    }
    let shift = px((from - target) as f32);
    let first = state.logical_scroll_top().item_ix.max(1);
    let last = virtual_lyric_count(count).saturating_sub(1);
    // One extra row on either side. At high resolution this remains bounded
    // by actual lyric row height (>=72 px); guard even unexpected measurements.
    let mut near = Vec::with_capacity(24);
    let mut first_intersecting = None;
    for index in first..last.min(first.saturating_add(128)) {
        let Some(bounds) = state.bounds_for_item(index) else {
            // A former active row may have just been invalidated for
            // remeasurement while later rows still have valid bounds.
            continue;
        };
        let target_top = bounds.top() + shift;
        let target_bottom = bounds.bottom() + shift;
        let margin = bounds.size.height.max(px(ROW_MIN_HEIGHT));
        if target_top > viewport.bottom() + margin && bounds.top() > viewport.bottom() + margin {
            break;
        }
        let Some(real) = lyric_index_from_virtual(index, count) else {
            continue;
        };
        if first_intersecting.is_none()
            && target_bottom >= viewport.top()
            && target_top <= viewport.bottom()
        {
            first_intersecting = Some(real);
        }
        if (target_bottom >= viewport.top() - margin && target_top <= viewport.bottom() + margin)
            || (bounds.bottom() >= viewport.top() && bounds.top() <= viewport.bottom())
        {
            near.push((index, real));
        }
    }
    let first_line = first_intersecting.or_else(|| near.first().map(|(_, real)| *real));
    first_line.map_or_else(Vec::new, |first_line| {
        near.into_iter()
            .map(|(index, real)| {
                (
                    index,
                    compute_fluid_stagger_delay_ms(first_line, current, real, bright),
                )
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn individual_rows_delay_and_retarget_continuously() {
        let p = LyricSpringParams::LINE_SEEK;
        let mut base = LyricSpringState::new(p, true);
        base.retarget(0.0, p);
        let now = Instant::now();
        let mut rows = StaggeredRows::default();
        rows.retarget(
            base,
            0.0,
            200.0,
            p,
            &[(1, 0.0), (2, 50.0), (3, 100.0)],
            true,
            now,
        );
        rows.advance(0.0, now + Duration::from_millis(25));
        assert!(rows.rows[0].spring.value() > 0.0);
        assert_eq!(rows.rows[1].spring.value(), 0.0);
        assert_eq!(rows.rows[2].spring.value(), 0.0);
        let mid = now + Duration::from_millis(75);
        rows.advance(20.0, mid);
        assert!(rows.rows[1].spring.value() > 0.0);
        assert_eq!(rows.rows[2].spring.value(), 0.0);
        let before = rows.rows[0].spring;
        rows.retarget(
            base,
            20.0,
            100.0,
            p,
            &[(1, 0.0), (2, 50.0), (3, 100.0)],
            true,
            mid,
        );
        assert_eq!(rows.rows[0].spring.value(), before.value());
        assert_eq!(rows.rows[0].spring.velocity(), before.velocity());
        assert!(rows.active());
        rows.advance(100.0, mid + Duration::from_secs(10));
        assert!(!rows.active());
        rows.clear_if_settled(false);
        assert_eq!(rows.offset(1), px(0.0));
    }
    #[test]
    fn original_spacing_preserves_last_anchor() {
        assert_eq!(row_spacing(0, 4), px(18.0));
        assert_eq!(row_spacing(3, 4), px(0.0));
    }
    #[test]
    fn fluid_stagger_scales_by_motion_style_and_stays_bounded() {
        assert_eq!(compute_fluid_stagger_delay_ms(2, Some(4), 2, false), 0.0);
        assert_eq!(compute_fluid_stagger_delay_ms(2, Some(4), 3, false), 42.0);
        assert_eq!(compute_fluid_stagger_delay_ms(2, Some(4), 3, true), 30.0);
        assert_eq!(compute_fluid_stagger_delay_ms(0, Some(0), 50, false), 360.0);
        assert_eq!(compute_fluid_stagger_delay_ms(0, Some(0), 50, true), 240.0);
    }
}
