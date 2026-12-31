//! Product karaoke clock and actual GPU alpha sweep for shaped words.
//!
//! ListenFree-desktop@09e69cfe LyricsPanel.qml:25–64, 218–241,
//! 500–565 and shaders/lyric-word.frag. The decoder stays authoritative;
//! extrapolation is only a bounded, monotonic presentation effect.
use super::{lrc::LrcWord, primary::{Sweep, Zoom}};
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, ParentElement, Pixels, Rgba, ShapedLine, SharedString, Style, Styled, TextAlign,
    Window, div, point, px, relative,
};
use palette::IntoColor;
use std::time::Instant;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug)]
pub(crate) struct LyricPlayhead {
    observed: u64,
    shown: f64,
    received: Instant,
    frame: Instant,
    running: bool,
    pending_seek: bool,
    seek_revision: u64,
}

impl LyricPlayhead {
    pub(crate) fn new(position: u64, now: Instant) -> Self {
        Self {
            observed: position,
            shown: position as f64,
            received: now,
            frame: now,
            running: false,
            pending_seek: false,
            seek_revision: 0,
        }
    }

    pub(crate) fn reset(&mut self, position: u64, now: Instant) {
        let revision = self.seek_revision;
        *self = Self::new(position, now);
        self.seek_revision = revision;
    }

    pub(crate) fn observe(&mut self, position: u64, now: Instant, running: bool) -> bool {
        // Frame requests stop in instrumental/word gaps. Advance from the
        // previous decoder anchor before judging a new observation so a long
        // ordinary gap cannot masquerade as a seek.
        if self.running {
            self.advance(now);
        }
        let age = now.saturating_duration_since(self.received).as_secs_f64() * 1000.0;
        let seek =
            self.pending_seek || (position as f64 - self.shown).abs() > (age + 350.0).max(650.0);
        self.pending_seek = false;
        if seek || !running || !self.running {
            self.shown = position as f64;
            self.frame = now;
        }
        self.observed = position;
        self.received = now;
        self.running = running;
        seek
    }

    /// Pause, setting/visibility changes, and reopening reset presentation time
    /// to the actual decoder position, never to a previous extrapolated value.
    pub(crate) fn configure(&mut self, running: bool, now: Instant) {
        if self.running != running {
            self.shown = self.observed as f64;
            self.received = now;
            self.frame = now;
            self.running = running;
        }
    }

    /// Smooth play/pause transition without snapping the visual karaoke sweep
    /// backward to a stale decoder tick.
    pub(crate) fn set_playing(&mut self, running: bool, now: Instant) {
        if self.running == running {
            return;
        }
        if self.running {
            self.advance(now);
        }
        self.running = running;
        self.received = now;
        self.frame = now;
    }

    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        if !self.running {
            return false;
        }
        let delta = now.saturating_duration_since(self.frame).as_secs_f64() * 1000.0;
        self.frame = now;
        let age = now.saturating_duration_since(self.received).as_secs_f64() * 1000.0;
        let expected = self.observed as f64 + age.min(250.0);
        let correction = (expected - self.shown - delta).clamp(-delta * 0.2, delta * 0.2);
        let next = self
            .shown
            .max((self.observed as f64 + 250.0).min(self.shown + delta + correction));
        let changed = next > self.shown;
        self.shown = next;
        changed
    }

    pub(crate) fn position(&self) -> f64 {
        self.shown
    }

    pub(crate) fn mark_seek(&mut self) {
        self.pending_seek = true;
    }
    pub(crate) fn sync_seek_revision(&mut self, revision: u64) {
        if revision != self.seek_revision {
            self.seek_revision = revision;
            self.mark_seek();
        }
    }

    /// Only animate during a word's actual sweep or retained one-second lift.
    /// Decoder observations wake the view in gaps; a stalled decoder stops at +250ms.
    pub(crate) fn needs_frame(&self, words: &[LrcWord]) -> bool {
        self.running
            && self.shown < self.observed as f64 + 250.0
            && effect_window(words, self.shown)
    }
}

const EMPHASIS_THRESHOLD_MS: f64 = 720.0;
const ORDINARY_RELEASE_MS: f64 = 380.0;
const LIFT_MIN_MS: f64 = 260.0;
const LIFT_MAX_MS: f64 = 780.0;
const LIFT_EM: f32 = -0.075;

pub(crate) fn progress(word: &LrcWord, position: f64) -> f32 {
    ((position - word.time_ms as f64) / word.duration_ms.max(1) as f64).clamp(0.0, 1.0) as f32
}

fn lift_span_ms(word: &LrcWord) -> f64 {
    (word.duration_ms as f64).clamp(LIFT_MIN_MS, LIFT_MAX_MS)
}

pub(crate) fn visual_changed(
    words: &[LrcWord],
    before: f64,
    after: f64,
    animation: bool,
    karaoke: bool,
) -> bool {
    (animation && before != after && (effect_window(words, before) || effect_window(words, after)))
        || words.iter().any(|word| {
            let span = lift_span_ms(word);
            let lift = |position: f64| ((position - word.time_ms as f64) / span).clamp(0.0, 1.0);
            (karaoke && progress(word, before) != progress(word, after))
                || (animation && lift(before) != lift(after))
        })
}

/// The legacy CSS ease-out (0,0,.58,1), sampled once on a 32 interval table.
/// Moving an already shaped glyph never changes its line advance, size or atlas key.
fn lift_curve(value: f32) -> f32 {
    static VALUES: std::sync::OnceLock<[f32; 33]> = std::sync::OnceLock::new();
    let values = VALUES.get_or_init(|| {
        std::array::from_fn(|i| {
            if i == 0 {
                return 0.0;
            }
            if i == 32 {
                return 1.0;
            }
            let x = i as f32 / 32.0;
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..12 {
                let t = (lo + hi) * 0.5;
                let u = 1.0 - t;
                let bx = 3.0 * u * t * t * 0.58 + t * t * t;
                if bx < x {
                    lo = t;
                } else {
                    hi = t;
                }
            }
            let t = (lo + hi) * 0.5;
            3.0 * (1.0 - t) * t * t + t * t * t
        })
    });
    let x = value.clamp(0.0, 1.0) * 32.0;
    let i = (x.floor() as usize).min(31);
    values[i] + (values[i + 1] - values[i]) * (x - i as f32)
}

fn vertical_lift(word: &LrcWord, position: f64, focus: f32, animation: bool) -> f32 {
    if !animation {
        return 0.0;
    }
    let t = ((position - word.time_ms as f64) / lift_span_ms(word)).clamp(0.0, 1.0) as f32;
    LIFT_EM * lift_curve(t) * focus.clamp(0.0, 1.0)
}

// Original sustained-note grouping, including final-group boost. No
// allocation is needed to scan token groups: grapheme boundaries stay in the
// real shaped token, timing/whitespace are never fabricated.
#[derive(Clone, Copy, Debug, Default)]
struct AccentGroup {
    emphasized: bool,
    start: f64,
    duration: f64,
    glow: f32,
    amount: f32,
    count: usize,
}
fn ink_count(s: &str) -> usize {
    s.graphemes(true).filter(|g| !g.trim().is_empty()).count()
}
fn is_cjk(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| {
            matches!(c as u32,
        0x0800..=0x9fff | 0x20000..=0x2a6df | 0x2a700..=0x2b73f |
        0x2b740..=0x2b81f | 0x2b820..=0x2ceaf | 0x2ceb0..=0x2ebef |
        0x2ebf0..=0x2ee5f | 0x30000..=0x3134f | 0x31350..=0x323af |
        0xfa0e | 0xfa0f | 0xfa11 | 0xfa13 | 0xfa14 | 0xfa1f | 0xfa21 |
        0xfa23 | 0xfa24 | 0xfa27 | 0xfa28 | 0xfa29)
        })
}
fn mergeable(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !is_cjk(text) && !text.chars().any(char::is_whitespace)
}
fn eligible(text: &str, duration: f64) -> bool {
    let text = text.trim();
    duration >= EMPHASIS_THRESHOLD_MS
        && (is_cjk(text) || (2..=8).contains(&text.encode_utf16().count()))
}
fn group_at(words: &[LrcWord], first: usize, last_visible: Option<usize>) -> (usize, AccentGroup) {
    let mut end = first + 1;
    // Adjacent non-CJK syllables without a space become one audible group.
    while end < words.len()
        && mergeable(&words[end - 1].text)
        && !words[end - 1].text.ends_with(char::is_whitespace)
        && mergeable(&words[end].text)
        && !words[end].text.starts_with(char::is_whitespace)
    {
        end += 1;
    }
    let group = &words[first..end];
    let mut start = f64::INFINITY;
    let mut stop = 0.0f64;
    let mut count = 0usize;
    let mut utf16 = 0usize;
    let mut emphasized = false;
    for word in group {
        start = start.min(word.time_ms as f64);
        stop = stop.max(word.time_ms as f64 + word.duration_ms as f64);
        count += ink_count(&word.text);
        utf16 += word.text.trim().encode_utf16().count();
        emphasized |= eligible(&word.text, word.duration_ms as f64);
    }
    emphasized |= !is_cjk(words[first].text.trim())
        && (2..=8).contains(&utf16)
        && stop - start >= EMPHASIS_THRESHOLD_MS;
    let last = last_visible.is_some_and(|last| first <= last && last < end);
    let duration = (stop - start).max(EMPHASIS_THRESHOLD_MS);
    let strength = duration / 1700.0;
    let amount = (0.68
        * if strength <= 1.0 {
            strength
        } else {
            strength.sqrt()
        }
        * if last { 1.45 } else { 1.0 })
    .min(1.35);
    let glow_strength = duration / 2200.0;
    let curve = if glow_strength <= 1.0 {
        glow_strength.powi(2)
    } else {
        glow_strength.sqrt()
    };
    let glow = (0.58 * amount)
        .max(0.65 * curve * if last { 1.4 } else { 1.0 })
        .min(0.94);
    (
        end,
        AccentGroup {
            emphasized: emphasized && count > 0,
            start,
            duration: duration * if last { 1.2 } else { 1.0 },
            glow: glow as f32,
            amount: amount as f32,
            count,
        },
    )
}
fn effect_window(words: &[LrcWord], position: f64) -> bool {
    if words.iter().any(|w| {
        let start = w.time_ms as f64;
        let tail = (w.duration_ms as f64 + ORDINARY_RELEASE_MS).max(lift_span_ms(w));
        position >= start && position < start + tail
    }) {
        return true;
    }
    let last = words.iter().rposition(|w| !w.text.trim().is_empty());
    let mut i = 0;
    while i < words.len() {
        let (next, group) = group_at(words, i, last);
        if group.emphasized
            && position >= group.start
            && position
                < group.start
                    + group.duration
                        * (1.0
                            + group.count.saturating_sub(1) as f64
                                / (2.4 * group.count.max(1) as f64))
        {
            return true;
        }
        i = next;
    }
    false
}

fn sampled_curve(value: f32, rise: bool) -> f32 {
    fn table(rise: bool) -> [f32; 33] {
        let (x1, y1, x2, y2) = if rise {
            (0.2, 0.4, 0.58, 1.)
        } else {
            (0.3, 0.0, 0.58, 1.)
        };
        std::array::from_fn(|i| {
            if i == 0 {
                return 0.0;
            }
            if i == 32 {
                return 1.0;
            }
            let x = i as f32 / 32.;
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..12 {
                let t = (lo + hi) * 0.5;
                let u = 1. - t;
                if 3. * u * u * t * x1 + 3. * u * t * t * x2 + t * t * t < x {
                    lo = t;
                } else {
                    hi = t;
                }
            }
            let t = (lo + hi) * 0.5;
            let u = 1. - t;
            3. * u * u * t * y1 + 3. * u * t * t * y2 + t * t * t
        })
    }
    static RISE: std::sync::OnceLock<[f32; 33]> = std::sync::OnceLock::new();
    static FALL: std::sync::OnceLock<[f32; 33]> = std::sync::OnceLock::new();
    let values = if rise {
        RISE.get_or_init(|| table(true))
    } else {
        FALL.get_or_init(|| table(false))
    };
    let x = value.clamp(0.0, 1.0) * 32.;
    let i = (x.floor() as usize).min(31);
    values[i] + (values[i + 1] - values[i]) * (x - i as f32)
}
#[derive(Clone, Copy, Default)]
struct WordAccent {
    group: AccentGroup,
    offset: usize,
    count: usize,
    start: f64,
    duration: f64,
    position: f64,
    enabled: bool,
}
impl WordAccent {
    fn active(self) -> bool {
        if !self.enabled || self.count == 0 {
            return false;
        }
        if self.group.emphasized {
            let g = self.group;
            let step = g.duration / (2.4 * g.count.max(1) as f64);
            self.position >= g.start + step * self.offset as f64
                && self.position
                    < g.start + step * (self.offset + self.count - 1) as f64 + g.duration
        } else {
            self.position >= self.start
                && self.position < self.start + self.duration + ORDINARY_RELEASE_MS
        }
    }
    fn envelope(self, ordinal: usize, focus: f32) -> f32 {
        if !self.enabled || focus <= 0.0 {
            return 0.0;
        }
        if self.group.emphasized {
            let g = self.group;
            let t = (self.position
                - g.start
                - g.duration * (self.offset + ordinal) as f64 / (2.4 * g.count.max(1) as f64))
                / g.duration;
            if !(0.0..1.0).contains(&t) {
                return 0.0;
            }
            (if t < 0.5 {
                sampled_curve((t * 2.) as f32, true)
            } else {
                1.0 - sampled_curve((t * 2. - 1.) as f32, false)
            }) * focus
        } else {
            let t = self.position - self.start;
            if t < 0. || t >= self.duration + ORDINARY_RELEASE_MS {
                return 0.0;
            }
            lift_curve((t / self.duration.clamp(80., 210.)) as f32)
                * (1. - sampled_curve(((t - self.duration) / ORDINARY_RELEASE_MS) as f32, false))
                * focus
        }
    }
    fn halo(self, ordinal: usize, focus: f32) -> (f32, f32) {
        let env = self.envelope(ordinal, focus);
        if self.group.emphasized {
            (
                (0.18 + self.group.glow * 0.24).clamp(0.20, 0.42),
                self.group.glow * env,
            )
        } else {
            (0.17, 0.38 * env)
        }
    }
    /// Scale and translation in em; stable shaped advances and atlas keys.
    /// The original center-out spread is bounded for malformed, very long
    /// timed tokens, so a single lyric cannot dilate a paint layer arbitrarily.
    fn geometry(self, ordinal: usize, focus: f32) -> (f32, f32, f32) {
        let env = self.envelope(ordinal, focus);
        if self.group.emphasized {
            let e = self.group.amount * env;
            let ordinal = (self.offset + ordinal) as f32;
            (
                1.0 + 0.115 * e,
                (-0.036 * e * (self.group.count as f32 / 2.0 - ordinal)).clamp(-1.0, 1.0),
                -0.058 * e,
            )
        } else {
            (1.0 + 0.055 * env, 0., -0.042 * env)
        }
    }
}
fn ordinal_for_glyph(text: &str, byte: usize) -> Option<(usize, usize, usize)> {
    let mut ordinal = 0;
    for (at, g) in text.grapheme_indices(true) {
        if (at..at + g.len()).contains(&byte) {
            return (!g.trim().is_empty()).then_some((ordinal, at, at + g.len()));
        }
        if !g.trim().is_empty() {
            ordinal += 1;
        }
    }
    None
}

/// The shader consumes one glyph primitive per actual font glyph (and the
/// existing color-glyph path for emoji). The soft edge is evaluated per pixel,
/// never by painting over duplicate text or splitting unicode into characters.
struct KaraokeWord {
    text: SharedString,
    /// Monochrome base color used for unreached glyphs (and full word in monochrome mode).
    foreground: Rgba,
    /// Optional theme accent color applied strictly to reached/sung glyphs and their halo.
    sung_color: Option<Rgba>,
    halo_color: Option<Rgba>,
    phase: f32,
    focus: f32,
    lift_em: f32,
    karaoke: bool,
    accent: WordAccent,
    zoom: Option<Zoom>,
}

struct WordLayout {
    line: ShapedLine,
    /// Shaped only for the single actively sweeping word (`0 < phase < 1`) when
    /// `sung_color` differs from monochrome `foreground`.
    sung_line: Option<ShapedLine>,
    font_size: Pixels,
    line_height: Pixels,
}

impl IntoElement for KaraokeWord {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for KaraokeWord {
    type RequestLayoutState = WordLayout;
    type PrepaintState = ();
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(
            style
                .line_height
                .to_pixels(font_size.into(), window.rem_size()),
        );
        let mut run = style.to_run(self.text.len());
        let split_sweep = self.sung_color.is_some()
            && self.karaoke
            && self.phase > 0.0
            && self.phase < 1.0;
        let single_color = if let Some(sc) = self.sung_color
            && (!self.karaoke || self.phase >= 1.0)
        {
            sc
        } else {
            self.foreground
        };
        run.color = single_color.into_color();
        run.color.alpha = 1.0; // Sweep controls opacity without creating extra glyph cache variants.
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &[run], None);
        let sung_line = if split_sweep && let Some(sc) = self.sung_color {
            let mut srun = style.to_run(self.text.len());
            srun.color = sc.into_color();
            srun.color.alpha = 1.0;
            Some(
                window
                    .text_system()
                    .shape_line(self.text.clone(), font_size, &[srun], None),
            )
        } else {
            None
        };
        let mut layout = Style::default();
        layout.size.width = line.width().ceil().into();
        layout.size.height = line_height.into();
        layout.max_size.width = relative(1.0).into();
        layout.flex_shrink = 0.0;
        let id = window.request_layout(layout, [], cx);
        (
            id,
            WordLayout {
                line,
                sung_line,
                font_size,
                line_height,
            },
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let sung = self.foreground.alpha * (0.2 + 0.8 * self.focus);
        let unsung = self.foreground.alpha * (0.2 + 0.24 * self.focus);
        let (sung, unsung) = if !self.karaoke {
            (self.foreground.alpha, self.foreground.alpha)
        } else if self.phase <= 0.0 {
            (unsung, unsung)
        } else if self.phase >= 1.0 {
            (sung, sung)
        } else {
            (sung, unsung)
        };
        let width = layout.line.width().as_f32();
        // Original edgeWidth = fontSize * .25 / measured word width and
        // head = mix(-edge, 1+edge, phase), expressed here in logical pixels.
        let edge = (layout.font_size.as_f32() * 0.25).max(width * 0.001);
        let head = bounds.origin.x + px(-edge + (width + 2.0 * edge) * self.phase);
        // Snap lift to existing glyph origin grid, not arbitrary glyph sizes.
        let y = window.pixel_snap(bounds.origin.y + layout.font_size * self.lift_em);
        let origin = point(bounds.origin.x, y);
        let animated = self.phase > 0.0 && self.accent.active() && self.focus > 0.0;
        if !animated {
            if let Some(sung_line) = &layout.sung_line {
                // Pass 1: monochrome base for unreached glyphs on the right of `head`.
                window.with_glyph_alpha_sweep(head, px(edge), unsung, unsung, |window| {
                    let _ = layout.line.paint(
                        origin,
                        layout.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                });
                // Pass 2: theme-colored sweep strictly over reached glyphs on the left of `head`.
                window.with_glyph_alpha_sweep(head, px(edge), sung, 0.0, |window| {
                    let _ = sung_line.paint(
                        origin,
                        layout.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                });
            } else {
                window.with_glyph_alpha_sweep(head, px(edge), sung, unsung, |window| {
                    let _ = layout.line.paint(
                        origin,
                        layout.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                });
            }
            return;
        }
        // Both the halo and sharp foreground share the same paint transform.
        // They are shaped/rasterized at the unmodified native font size.
        let line = &layout.line;
        let baseline = (layout.line_height - line.ascent - line.descent) / 2.0 + line.ascent;
        let mut mono_tint: gpui::Hsla = self.foreground.into_color();
        mono_tint.alpha = 1.0;
        let mut sung_tint: gpui::Hsla = self.sung_color.unwrap_or(self.foreground).into_color();
        sung_tint.alpha = 1.0;
        let mut halo_tint: gpui::Hsla = self.halo_color.unwrap_or(self.foreground).into_color();
        halo_tint.alpha = 1.0;
        let halo_boost = if self.halo_color.is_some() { 1.18 } else { 1.0 };
        // Cover the maximum bounded spread, expanded halo radius and scaled word width.
        // Ordinary short words still have a strictly local paint layer.
        let padding = layout.font_size * 2.1 + line.width() * 0.09 + px(4.0);
        let layer =
            Bounds::new(origin, gpui::size(line.width(), layout.line_height)).dilate(padding);
        let trimmed = self.text.trim();
        let start = self.text.len() - self.text.trim_start().len();
        let end = start + trimmed.len();
        let whole_center = (line.x_for_index(start) + line.x_for_index(end)) / 2.0;
        let paint = |window: &mut Window, halo_only: bool, glyph_tint: gpui::Hsla| {
            window.paint_layer(layer, |window| {
                for run in &line.runs {
                    for glyph in &run.glyphs {
                        let info = ordinal_for_glyph(&self.text, glyph.index);
                        let (ordinal, center_x) =
                            info.map_or((0, whole_center), |(ordinal, a, b)| {
                                let center = if self.accent.group.emphasized {
                                    (line.x_for_index(a) + line.x_for_index(b)) / 2.0
                                } else {
                                    whole_center
                                };
                                (ordinal, center)
                            });
                        let (scale, dx, dy) = if info.is_some() {
                            self.accent.geometry(ordinal, self.focus)
                        } else {
                            (1., 0., 0.)
                        };
                        let center =
                            point(origin.x + center_x, origin.y + layout.line_height / 2.0);
                        let shift = point(layout.font_size * dx, layout.font_size * dy);
                        let (scale, shift) = match &self.zoom {
                            Some(zoom) => zoom.compose(center, scale, shift),
                            None => (scale, shift),
                        };
                        let position = point(
                            origin.x + glyph.position.x,
                            origin.y + baseline + glyph.position.y,
                        );
                        if halo_only {
                            if glyph.is_emoji || info.is_none() {
                                continue;
                            }
                            let (radius, alpha) = self.accent.halo(ordinal, self.focus);
                            let opacity = (alpha * halo_boost * sung).min(0.98);
                            if opacity <= 0.001 {
                                continue;
                            }
                            window.with_glyph_geometry(center, scale, shift, |window| {
                                window.with_glyph_halo(
                                    layout.font_size * radius,
                                    head,
                                    px(edge),
                                    opacity,
                                    self.phase >= 1.0,
                                    |window| {
                                        let _ = window.paint_glyph(
                                            position,
                                            run.font_id,
                                            glyph.id,
                                            layout.font_size,
                                            halo_tint,
                                        );
                                    },
                                );
                            });
                        } else {
                            window.with_glyph_geometry(center, scale, shift, |window| {
                                if glyph.is_emoji {
                                    let _ = window.paint_emoji(
                                        position,
                                        run.font_id,
                                        glyph.id,
                                        layout.font_size,
                                    );
                                } else {
                                    let _ = window.paint_glyph(
                                        position,
                                        run.font_id,
                                        glyph.id,
                                        layout.font_size,
                                        glyph_tint,
                                    );
                                }
                            });
                        }
                    }
                }
            });
        };
        paint(window, true, halo_tint);
        if self.sung_color.is_some() && self.karaoke && self.phase < 1.0 {
            // Unreached glyphs remain pure monochrome; reached glyphs sweep into theme color.
            window.with_glyph_alpha_sweep(head, px(edge), unsung, unsung, |window| {
                paint(window, false, mono_tint);
            });
            window.with_glyph_alpha_sweep(head, px(edge), sung, 0.0, |window| {
                paint(window, false, sung_tint);
            });
        } else {
            let fg_tint = if !self.karaoke || self.phase >= 1.0 {
                sung_tint
            } else {
                mono_tint
            };
            window.with_glyph_alpha_sweep(head, px(edge), sung, unsung, |window| {
                paint(window, false, fg_tint);
            });
        }
    }
}

pub(super) fn word_elements(
    words: &[LrcWord],
    quiet: Rgba,
    sweep: Option<Sweep>,
    zoom: Option<Zoom>,
) -> impl Iterator<Item = AnyElement> + '_ {
    let last = sweep.as_ref().and_then(|_| words.iter().rposition(|w| !w.text.trim().is_empty()));
    let mut end = 0;
    let mut group = AccentGroup::default();
    let mut offset = 0;
    words.iter().enumerate().map(move |(index, word)| {
        let Some(Sweep { position, foreground, animation, .. }) = sweep else {
            // Identical token widths and line breaks, no grouping, progress
            // lookup, grapheme scan or active effects on a resting line.
            return word_element(word, quiet, None, WordAccent::default(), None);
        };
        if index >= end {
            (end, group) = group_at(words, index, last);
            offset = 0;
        }
        let accent = WordAccent {
            group,
            offset,
            count: ink_count(&word.text),
            start: word.time_ms as f64,
            duration: word.duration_ms.max(1) as f64,
            position,
            enabled: animation,
        };
        offset += accent.count;
        word_element(word, foreground, sweep.as_ref(), accent, zoom.clone())
    })
}

fn word_element(
    word: &LrcWord,
    foreground: Rgba,
    sweep: Option<&Sweep>,
    accent: WordAccent,
    zoom: Option<Zoom>,
) -> AnyElement {
    let phase = sweep.map_or(0., |s| progress(word, s.position));
    let focus = sweep.map_or(0., |s| s.focus.clamp(0., 1.));
    let halo_color = sweep.and_then(|s| s.halo_color);
    let karaoke = sweep.is_some_and(|s| s.karaoke);
    // Do not send multiline/empty malformed tokens to single-line shaper.
    // Keep the same source text and a real native non-timed fallback.
    if word.text.is_empty() || word.text.contains(['\r', '\n']) {
        let base_c = if !karaoke || phase >= 0.5 {
            halo_color.unwrap_or(foreground)
        } else {
            foreground
        };
        return div()
            .text_color(Rgba {
                alpha: foreground.alpha
                    * if karaoke {
                        0.2 + 0.2 * focus + 0.6 * focus * phase
                    } else {
                        1.0
                    },
                ..base_c
            })
            .child(word.text.clone())
            .into_any_element();
    }
    KaraokeWord {
        text: word.text.clone(),
        foreground,
        sung_color: halo_color,
        halo_color,
        phase,
        focus,
        lift_em: sweep.map_or(0., |s| vertical_lift(word, s.position, focus, s.animation)),
        zoom,
        karaoke,
        accent,
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    #[test]
    fn decoder_clock_smooth_bounded_and_monotonic_then_seek_resets() {
        let now = Instant::now();
        let mut clock = LyricPlayhead::new(1000, now);
        clock.configure(true, now);
        assert!(clock.advance(at(now, 16)));
        assert_eq!(clock.position(), 1016.0);
        assert!(!clock.observe(1010, at(now, 33), true));
        assert!(clock.advance(at(now, 34)));
        let p = clock.position();
        assert!(p > 1016.0 && p < 1034.0);
        assert!(clock.advance(at(now, 400)));
        assert_eq!(clock.position(), 1260.0);
        assert!(!clock.advance(at(now, 500)));
        assert!(clock.observe(200, at(now, 510), true));
        assert_eq!(clock.position(), 200.0);
        clock.mark_seek();
        assert!(clock.observe(150, at(now, 515), true));
        assert_eq!(clock.position(), 150.0);
        clock.configure(false, at(now, 520));
        assert!(!clock.advance(at(now, 700)));
        assert_eq!(clock.position(), 150.0);
    }

    #[test]
    fn ordinary_decoder_updates_in_long_gaps_do_not_become_false_seeks() {
        let now = Instant::now();
        let mut clock = LyricPlayhead::new(0, now);
        clock.configure(true, now);
        for step in 1..100 {
            let pos = step * 33;
            assert!(!clock.observe(pos, at(now, pos), true));
        }
        assert!((clock.position() - 99.0 * 33.0).abs() < 40.0);
        clock.sync_seek_revision(1);
        assert!(clock.observe(3200, at(now, 3300), true));
        assert_eq!(clock.position(), 3200.0);
        clock.reset(3200, at(now, 3301));
        clock.sync_seek_revision(1);
        assert!(!clock.observe(3201, at(now, 3302), true));
    }

    #[test]
    fn real_syllables_group_and_final_glow_has_staggered_ordinals() {
        let words = [
            LrcWord {
                time_ms: 0,
                duration_ms: 600,
                text: "syn".into(),
            },
            LrcWord {
                time_ms: 600,
                duration_ms: 600,
                text: "th".into(),
            },
            LrcWord {
                time_ms: 1200,
                duration_ms: 50,
                text: " ".into(),
            },
        ];
        let (end, g) = group_at(&words, 0, Some(1));
        assert_eq!(end, 2);
        assert_eq!(g.count, 5);
        assert!(g.emphasized);
        assert_eq!(g.duration, 1440.);
        let mut accent = WordAccent {
            group: g,
            offset: 0,
            count: 3,
            start: 0.,
            duration: 600.,
            position: 100.,
            enabled: true,
        };
        assert!(accent.active());
        assert!(accent.halo(0, 1.).1 > 0.);
        assert_eq!(accent.halo(2, 1.).1, 0.);
        accent.position = 2000.;
        assert!(!accent.active());
        assert!(effect_window(&words, 1500.));
        assert!(!effect_window(&words, 2200.));
    }

    #[test]
    fn geometry_is_staggered_bounded_and_resets_without_relayout() {
        let group = AccentGroup {
            emphasized: true,
            start: 0.,
            duration: 2000.,
            glow: 0.6,
            amount: 1.2,
            count: 4,
        };
        let mut accent = WordAccent {
            group,
            offset: 0,
            count: 4,
            start: 0.,
            duration: 2000.,
            position: 500.,
            enabled: true,
        };
        let (scale, dx, dy) = accent.geometry(0, 1.);
        assert!(scale > 1.0 && scale <= 1.16);
        assert!(dx < 0.0 && dy < 0.0);
        assert_eq!(accent.geometry(3, 1.), (1., 0., 0.));
        accent.position = 1500.;
        assert!(accent.geometry(3, 1.).1 > 0.0);
        accent.position = 4000.;
        assert_eq!(accent.geometry(0, 1.), (1., 0., 0.));
        accent.group.count = 100_000;
        accent.position = 1000.;
        assert_eq!(accent.geometry(0, 1.).1, -1.0);
        accent.enabled = false;
        assert_eq!(accent.geometry(0, 1.), (1., 0., 0.));

        // Ordinary active words get crisp pop scale, bounce lift and luminous halo.
        let ordinary = WordAccent {
            group: AccentGroup::default(),
            offset: 0,
            count: 2,
            start: 100.,
            duration: 240.,
            position: 300.,
            enabled: true,
        };
        let (ord_scale, ord_dx, ord_dy) = ordinary.geometry(0, 1.);
        assert!(ord_scale > 1.04 && ord_scale <= 1.06);
        assert_eq!(ord_dx, 0.0);
        assert!(ord_dy < -0.035);
        let (ord_radius, ord_alpha) = ordinary.halo(0, 1.);
        assert!(ord_radius >= 0.16 && ord_alpha >= 0.35);
    }

    #[test]
    fn gap_and_stall_stop_frame_requests_and_lift_keeps_original_advance() {
        let now = Instant::now();
        let mut clock = LyricPlayhead::new(0, now);
        let words = [LrcWord {
            time_ms: 100,
            duration_ms: 200,
            text: "合成 test 🧪".into(),
        }];
        clock.configure(true, now);
        assert!(!clock.needs_frame(&words));
        clock.observe(110, at(now, 110), true);
        assert!(clock.needs_frame(&words));
        clock.advance(at(now, 500));
        assert!(!clock.needs_frame(&words));
        assert_eq!(progress(&words[0], 100.0), 0.0);
        assert_eq!(progress(&words[0], 200.0), 0.5);
        assert_eq!(progress(&words[0], 300.0), 1.0);
        assert_eq!(vertical_lift(&words[0], 100.0, 1.0, true), 0.0);
        assert!(vertical_lift(&words[0], 220.0, 1.0, true) < 0.0);
        assert_eq!(vertical_lift(&words[0], 400.0, 1.0, true), LIFT_EM);
        assert_eq!(vertical_lift(&words[0], 500.0, 1.0, false), 0.0);
    }
}
