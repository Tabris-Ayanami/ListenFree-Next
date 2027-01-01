//! LyricsPanel.qml:136–213, 312–392. Screen-space targets belong to rows.
//! One pass measures complete groups, a second positions them relative to the
//! focus. The cumulative heights are the only data kept for offscreen lines.
use super::original_presentation::{
    CURRENT_LINE_SCALE_ACTIVE_PERCENT, CURRENT_LINE_SCALE_INACTIVE_PERCENT,
    LYRIC_LIST_ITEM_SPACING_PX, LYRIC_ROW_MIN_HEIGHT_PX, LyricLayoutReason as Reason,
    LyricSpringParams as Params, LyricSpringState as Spring, coalesce_layout_reason,
    compute_row_stagger_delay_ms,
};
use std::ops::Range;
use std::time::{Duration, Instant};

pub(crate) const INTERLUDE_HEIGHT: f32 = 22.0;
const GAP: f64 = LYRIC_LIST_ITEM_SPACING_PX as f64;
const MIN: f64 = LYRIC_ROW_MIN_HEIGHT_PX as f64;

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub count: usize,
    pub height: f64,
    pub focus: Option<usize>,
    pub ratio: f64,
    pub interlude: Option<usize>,
    pub params: Params,
    pub bright: bool,
    pub animate: bool,
    pub spring: bool,
    pub scale: bool,
    pub now: Instant,
}

impl Frame {
    fn scale_target(&self, index: usize) -> f64 {
        if self.scale && self.focus != Some(index) {
            CURRENT_LINE_SCALE_INACTIVE_PERCENT as f64
        } else {
            CURRENT_LINE_SCALE_ACTIVE_PERCENT as f64
        }
    }
}

// The browse anchor refers to an actual row, so newly measured text above
// that row cannot drag the viewport when the user is reading elsewhere.
#[derive(Clone, Copy)]
struct Anchor {
    index: usize,
    center: f64,
}

#[derive(Default)]
struct Metrics {
    heights: Vec<f32>,
    starts: Vec<f64>,
}

impl Metrics {
    fn reset(&mut self, count: usize) {
        self.heights.clear();
        self.heights.resize(count, 0.0);
        self.starts.clear();
        self.starts
            .extend((0..=count).map(|i| i as f64 * (MIN + GAP)));
    }

    fn height(&self, i: usize) -> f64 {
        (self.heights[i] as f64).max(MIN)
    }

    fn top(&self, i: usize, f: &Frame) -> f64 {
        self.starts[i]
            + if f.interlude.is_some_and(|before| i >= before) {
                INTERLUDE_HEIGHT as f64
            } else {
                0.0
            }
    }

    fn offset(&self, f: &Frame, manual: Option<Anchor>) -> f64 {
        let half = f.height * 0.5;
        let anchor = manual.or_else(|| {
            f.focus.map(|index| Anchor {
                index,
                center: f.height * f.ratio,
            })
        });
        let raw = if let Some(before) = f.interlude.filter(|_| manual.is_none()) {
            // The dots occupy their own gap immediately above the upcoming
            // lyric. Follow that gap's center, not the previous sung line.
            self.top(before, f) - INTERLUDE_HEIGHT as f64 * 0.5 - f.height * f.ratio
        } else {
            anchor.map_or(-half, |a| {
                self.top(a.index, f) + self.height(a.index) * 0.5 - a.center
            })
        };
        raw.clamp(-half, self.top(f.count, f) - GAP - half)
    }

    fn band(&self, f: &Frame, offset: f64, margin: f64) -> Range<usize> {
        // Binary search the measured prefix, with the optional instrumental
        // gap kept *outside* the next group's height and center.
        let first = self.starts[..f.count]
            .partition_point(|&y| y < offset - margin - INTERLUDE_HEIGHT as f64);
        let end = self.starts[..f.count].partition_point(|&y| y <= offset + f.height + margin);
        first.saturating_sub(1)..end
    }

    fn measure_band(
        &mut self,
        f: &Frame,
        manual: Option<Anchor>,
        mut measure: impl FnMut(usize) -> f32,
    ) -> (f64, Range<usize>) {
        loop {
            let offset = self.offset(f, manual);
            let band = self.band(f, offset, f.height * 0.4);
            let mut dirty = None;
            for index in band.clone() {
                if self.heights[index] == 0.0 {
                    let h = measure(index).max(LYRIC_ROW_MIN_HEIGHT_PX);
                    self.heights[index] = h;
                    if h > LYRIC_ROW_MIN_HEIGHT_PX {
                        dirty.get_or_insert(index);
                    }
                }
            }
            let Some(first) = dirty else {
                return (offset, band);
            };
            for i in first..f.count {
                self.starts[i + 1] = self.starts[i] + self.height(i) + GAP;
            }
            // Reselect before drawing. Any extra pass consumes at least one
            // previously unknown row. Estimated coordinates never reach paint.
        }
    }
}

// Only overscan and in-flight rows own springs. A retarget integrates to
// exactly the release time, preserving velocity across rapid line changes.
struct Row {
    index: usize,
    y: Spring,
    scale: Spring,
    delayed: Option<(Instant, f64, Params)>,
}

impl Row {
    fn new(i: usize, top: f64, f: &Frame) -> Self {
        let mut y = Spring::new(f.params, true);
        y.retarget(top, f.params);
        let mut scale = Spring::new(Params::SCALE_DEFAULT, true);
        scale.retarget(f.scale_target(i), Params::SCALE_DEFAULT);
        Self {
            index: i,
            y,
            scale,
            delayed: None,
        }
    }

    fn advance(&mut self, previous: Instant, now: Instant) {
        let dt = now.saturating_duration_since(previous).as_secs_f64();
        self.scale.advance(dt);
        if let Some((due, target, params)) = self.delayed
            && due <= now
        {
            self.delayed = None;
            let due = due.max(previous);
            self.y
                .advance(due.saturating_duration_since(previous).as_secs_f64());
            self.y.retarget(target, params);
            self.y
                .advance(now.saturating_duration_since(due).as_secs_f64());
        } else {
            self.y.advance(dt);
        }
    }

    fn retarget(&mut self, f: &Frame, top: f64, first: usize, reason: Reason) {
        self.scale.set_enabled(f.animate && reason != Reason::Snap);
        self.scale
            .retarget(f.scale_target(self.index), Params::SCALE_DEFAULT);
        let animate = f.animate && f.spring && !matches!(reason, Reason::Snap | Reason::Continuous);
        self.y.set_enabled(animate);
        let goal = self.delayed.map_or(self.y.target(), |(_, y, _)| y);
        if animate && (goal - top).abs() < 0.001 && !matches!(reason, Reason::Seek | Reason::Wheel)
        {
            return;
        }
        let pending = self.delayed.take();
        if animate && reason == Reason::Playback && top > -f.height * 0.4 && top < f.height * 1.4 {
            let delay_ms = compute_row_stagger_delay_ms(first, f.focus, self.index)
                * if f.bright { 0.6 } else { 1.0 };
            if delay_ms > 0.0 {
                // A rapid run of short lines may retarget a waiting row
                // before its release. Keep the earliest start and latest goal.
                let due = f.now + Duration::from_secs_f64(delay_ms / 1_000.0);
                let due = pending.map_or(due, |(previous, _, _)| due.min(previous));
                self.delayed = Some((due, top, f.params));
                return;
            }
        }
        self.y.retarget(top, f.params);
    }
}

#[derive(Default)]
pub(super) struct Sheet {
    metrics: Metrics,
    rows: Vec<Row>,
    previous: Option<Instant>,
    focus: Option<usize>,
    manual: Option<Anchor>,
    pending: Reason,
    height: f64,
    invalidated: bool,
}

impl Sheet {
    pub fn invalidate_metrics(&mut self) {
        self.invalidated = true;
    }

    pub fn seek(&mut self) {
        self.pending = Reason::Seek;
        self.manual = None;
    }

    pub fn resume(&mut self) {
        self.manual = None;
        self.pending = coalesce_layout_reason(self.pending, Reason::Playback);
    }

    pub fn scroll(&mut self, dy: f64, continuous: bool) {
        if !dy.is_finite() {
            return;
        }
        if self.manual.is_none() {
            self.manual = self.nearest_center();
        }
        if let Some(anchor) = &mut self.manual {
            anchor.center += dy;
            self.pending = if continuous {
                Reason::Continuous
            } else {
                Reason::Wheel
            };
        }
    }

    fn nearest_center(&self) -> Option<Anchor> {
        self.rows
            .iter()
            .map(|r| Anchor {
                index: r.index,
                center: r.y.value() + self.metrics.height(r.index) * 0.5,
            })
            .min_by(|a, b| {
                (a.center - self.height * 0.5)
                    .abs()
                    .total_cmp(&(b.center - self.height * 0.5).abs())
            })
    }

    pub fn active(&self) -> bool {
        self.rows
            .iter()
            .any(|row| row.y.running() || row.delayed.is_some() || row.scale.running())
    }

    pub fn seeking(&self) -> bool {
        self.pending == Reason::Seek
    }

    pub fn layout(&mut self, f: Frame, mut measure: impl FnMut(usize, f32) -> f32) {
        if f.count == 0 || f.height <= 0.0 {
            *self = Self::default();
            return;
        }
        if self.metrics.heights.len() != f.count {
            *self = Self::default();
            self.metrics.reset(f.count);
        } else if std::mem::take(&mut self.invalidated) {
            self.metrics.reset(f.count);
        }
        self.height = f.height;
        let previous = self.previous.replace(f.now);
        if let Some(previous) = previous {
            for row in &mut self.rows {
                row.advance(previous, f.now);
            }
        }

        let mut reason = std::mem::take(&mut self.pending);
        if self.manual.is_none() && self.focus != f.focus {
            reason = coalesce_layout_reason(reason, Reason::Playback);
        }
        self.focus = f.focus;
        let (offset, band) = self.metrics.measure_band(&f, self.manual, |i| {
            let scale = self
                .rows
                .iter()
                .find(|r| r.index == i)
                .map_or_else(|| f.scale_target(i), |r| r.scale.value());
            measure(i, (scale * 0.01) as f32)
        });
        let target = |i| self.metrics.top(i, &f) - offset;
        let first = band
            .clone()
            .find(|&i| target(i) + self.metrics.height(i) >= 0.0)
            .unwrap_or(band.start);
        let near = |i| target(i) < f.height && target(i) + self.metrics.height(i) > 0.0;
        let overlap = self
            .rows
            .iter()
            .any(|r| band.contains(&r.index) && near(r.index));
        if previous.is_none()
            || !overlap
            || (self.manual.is_none()
                && f.focus
                    .is_some_and(|i| !self.rows.iter().any(|r| r.index == i)))
        {
            // First draw / distant seek. Directly materialize the centered
            // band, never an intermediate frame at an estimated list offset.
            reason = Reason::Snap;
            self.rows.clear();
        }

        if self.manual.is_some() {
            let index = band
                .clone()
                .min_by(|&a, &b| {
                    let distance =
                        |i| (target(i) + self.metrics.height(i) * 0.5 - f.height * 0.5).abs();
                    distance(a).total_cmp(&distance(b))
                })
                .unwrap_or(first);
            self.manual = Some(Anchor {
                index,
                center: target(index) + self.metrics.height(index) * 0.5,
            });
        }

        self.rows.retain(|r| {
            band.contains(&r.index)
                || (r.y.value() < f.height && r.y.value() + self.metrics.height(r.index) > 0.0)
        });
        // Newly entering neighbors continue from their nearest retained
        // neighbor. This avoids a flash at the edge during a long wrapped line.
        for index in band {
            if let Err(at) = self.rows.binary_search_by_key(&index, |r| r.index) {
                let shift = self
                    .rows
                    .get(at)
                    .or_else(|| self.rows.last())
                    .map_or(0.0, |r| r.y.value() - target(r.index));
                self.rows
                    .insert(at, Row::new(index, target(index) + shift, &f));
            }
        }
        for row in &mut self.rows {
            row.retarget(&f, target(row.index), first, reason);
        }
    }

    pub fn visible(&self) -> impl Iterator<Item = (usize, f32, f32)> + '_ {
        self.rows.iter().filter_map(|r| {
            let top = r.y.value();
            (top < self.height + INTERLUDE_HEIGHT as f64
                && top + self.metrics.height(r.index) > 0.0)
                .then_some((r.index, top as f32, (r.scale.value() * 0.01) as f32))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(now: Instant, index: usize) -> Frame {
        Frame {
            count: 2_000,
            height: 820.0,
            focus: Some(index),
            ratio: 0.5,
            interlude: None,
            params: Params {
                stiffness: 170.0,
                damping: 2.2 * 170_f64.sqrt(),
                mass: 0.9,
            },
            bright: false,
            animate: true,
            spring: true,
            scale: true,
            now,
        }
    }

    fn mixed(i: usize, _: f32) -> f32 {
        // Single, translated, translated + romanized, and wrapped groups.
        [72.0, 96.0, 128.0, 172.0][i % 4]
    }

    fn y(sheet: &Sheet, i: usize) -> f32 {
        sheet.visible().find(|r| r.0 == i).unwrap().1
    }

    #[test]
    fn incoming_group_keeps_position_then_moves_to_anchor_without_relayout() {
        for rate in [30, 60, 120, 165] {
            let t = Instant::now();
            let mut sheet = Sheet::default();
            let mut f = frame(t, 402);
            let mut measured = 0;
            sheet.layout(f, |i, s| {
                measured += 1;
                mixed(i, s)
            });
            assert!(measured < 24);
            let incoming = y(&sheet, 403);
            assert_eq!(incoming, 410.0 + 64.0 + 18.0);
            let settled = 410.0 - 86.0;
            f.focus = Some(403);
            let mut previous = incoming;
            for n in 0..=rate * 2 {
                f.now = t + Duration::from_secs_f64(n as f64 / rate as f64);
                sheet.layout(f, mixed);
                let current = y(&sheet, 403);
                if n == 0 {
                    assert_eq!(current, incoming);
                }
                assert!(current <= previous + 0.001 && current >= settled - 0.001);
                previous = current;
            }
            assert_eq!(previous, settled);
            assert!(!sheet.active());
        }
    }

    #[test]
    fn repeated_short_lines_keep_first_release_time_and_latest_target() {
        let t = Instant::now();
        let mut f = frame(t, 51);
        let mut row = Row::new(51, 500.0, &f);
        row.retarget(&f, 400.0, 48, Reason::Playback);
        let (due, _, _) = row.delayed.unwrap();
        for step in 1..=2 {
            f.now = t + Duration::from_millis(step * 45);
            f.focus = Some(51 + step as usize);
            row.retarget(&f, 400.0 - step as f64 * 90.0, 48, Reason::Playback);
        }
        let (next, target, _) = row.delayed.unwrap();
        assert_eq!(next, due);
        assert_eq!(target, 220.0);
        row.advance(f.now, due + Duration::from_millis(16));
        assert!(row.y.value() < 500.0);
        assert_eq!(row.y.target(), target);
    }

    #[test]
    fn distant_seek_centers_directly_and_reflow_preserves_the_anchor() {
        let t = Instant::now();
        let mut sheet = Sheet::default();
        let mut f = frame(t, 3);
        sheet.layout(f, mixed);
        sheet.seek();
        f.focus = Some(1755);
        f.ratio = 0.7;
        sheet.layout(f, mixed);
        assert_eq!(y(&sheet, 1755), 574.0 - 86.0);
        assert!(!sheet.active());
        sheet.invalidate_metrics();
        f.now += Duration::from_millis(16);
        sheet.layout(f, |_, _| 108.0);
        assert_eq!(y(&sheet, 1755), 574.0 - 86.0);
        f.now += Duration::from_secs(2);
        sheet.layout(f, |_, _| 108.0);
        assert_eq!(y(&sheet, 1755), 574.0 - 54.0);
        f.animate = false;
        for (index, ratio) in [(0, 0.5), (607, 0.3), (1999, 0.5)] {
            f.focus = Some(index);
            f.ratio = ratio;
            sheet.layout(f, |_, _| 108.0);
            assert_eq!(y(&sheet, index), (820.0 * ratio - 54.0) as f32);
            assert!(!sheet.active());
        }
    }

    #[test]
    fn rapid_retarget_interlude_and_browsing_keep_independent_coordinates() {
        let t = Instant::now();
        let mut sheet = Sheet::default();
        let mut f = frame(t, 54);
        f.interlude = Some(55);
        sheet.layout(f, mixed);
        let before = y(&sheet, 55);
        assert_eq!(before, 410. + INTERLUDE_HEIGHT * 0.5);
        f.focus = Some(55);
        f.interlude = None;
        sheet.layout(f, mixed);
        assert_eq!(y(&sheet, 55), before);
        f.now += Duration::from_millis(240);
        sheet.layout(f, mixed);
        let moving = y(&sheet, 55);
        assert!(moving < before && moving > 324.);
        f.focus = Some(56);
        sheet.layout(f, mixed);
        assert_eq!(y(&sheet, 55), moving);
        sheet.scroll(-124.0, true);
        sheet.layout(f, mixed);
        let browsed = y(&sheet, 56);
        f.focus = Some(58);
        f.now += Duration::from_secs(1);
        sheet.layout(f, mixed);
        assert_eq!(y(&sheet, 56), browsed);
        sheet.resume();
        sheet.layout(f, mixed);
        f.now += Duration::from_secs(2);
        sheet.layout(f, mixed);
        assert_eq!(y(&sheet, 58), 410. - 64.);
    }
}
