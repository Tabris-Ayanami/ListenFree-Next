//! Device-independent QML geometry, color tokens, cubic Bezier easing, and
//! handle width animation state for the three original ListenFree settings sliders.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 197-198)
//! - `music_player_desktop/components/SettingsRow.qml` (lines 33-34, 84-85,
//!   232-261, 304)
//! - `music_player_desktop/components/ProgressBar.qml` (lines 19, 42-76)
//! - `music_player_desktop/components/AppTheme.qml` (lines 76, 80-88)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

// ---------------------------------------------------------------------------
// Exact QML layout constants
// ---------------------------------------------------------------------------

/// `SettingsRow.qml:84-85`.
pub const ROW_EDITOR_WIDTH: f32 = 206.0;
pub const ROW_EDITOR_HEIGHT: f32 = 32.0;

/// `SettingsRow.qml:239, 241, 259, 304` + `AppTheme.qml:76`.
pub const SLIDER_CONTROL_HEIGHT: f32 = 18.0;
pub const SLIDER_VALUE_GAP: f32 = 11.0;
pub const VALUE_LABEL_FONT_SIZE: f32 = 11.0;
pub const VALUE_LABEL_FONT_FAMILY: &str = "Microsoft YaHei UI";
pub const DISABLED_OPACITY: f32 = 0.5;

/// `ProgressBar.qml:19, 45-46, 55, 63-67`.
pub const TRACK_HEIGHT: f32 = 4.0;
pub const TRACK_RADIUS: f32 = 2.0;
pub const HANDLE_WIDTH_NORMAL: f32 = 14.0;
pub const HANDLE_WIDTH_HOVER: f32 = 17.0;
pub const HANDLE_WIDTH_PRESSED: f32 = 19.0;
pub const HANDLE_HEIGHT_NORMAL: f32 = 7.0;
pub const HANDLE_HEIGHT_PRESSED: f32 = 9.0;
pub const HANDLE_BORDER_WIDTH: f32 = 1.0;

/// `ProgressBar.qml:72-74` + `AppTheme.qml:82`.
pub const HANDLE_ANIM_BASE_MS: f32 = 120.0;
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;
pub const HANDLE_BEZIER: [f32; 4] = [0.23, 1.0, 0.32, 1.0];

/// Handle visual size buckets matching `ProgressBar.qml:63-64`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HandleSizeState {
    #[default]
    Normal,
    Hovered,
    Pressed,
}

impl HandleSizeState {
    pub const fn target_width(self) -> f32 {
        match self {
            Self::Normal => HANDLE_WIDTH_NORMAL,
            Self::Hovered => HANDLE_WIDTH_HOVER,
            Self::Pressed => HANDLE_WIDTH_PRESSED,
        }
    }

    pub const fn target_height(self) -> f32 {
        match self {
            Self::Normal | Self::Hovered => HANDLE_HEIGHT_NORMAL,
            Self::Pressed => HANDLE_HEIGHT_PRESSED,
        }
    }
}

// ---------------------------------------------------------------------------
// Palette tokens (GPUI byte order: `rgba` is `0xRR_GG_BB_AA`)
// ---------------------------------------------------------------------------

/// Color palette resolved for light/dark mode from `SettingsRow.qml`,
/// `ProgressBar.qml`, `SettingsPage.qml`, and `AppTheme.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OriginalSliderPalette {
    pub is_dark: bool,
    /// `SettingsRow.qml:244`: `darkMode ? "#55616b" : "#e5e7e9"`.
    pub track_rgb: u32,
    /// `SettingsRow.qml:245` + `AppTheme.qml:88`: `darkMode ? "#b5bdc5" : "#58636d"`.
    pub fill_rgb: u32,
    /// `SettingsRow.qml:246`: `"white"` (overrides `ProgressBar`'s `#f7f8f9`).
    pub handle_rgb: u32,
    /// `ProgressBar.qml:68`: QML `#42ffffff` (dark) / `#24000000` (light).
    pub handle_border_rgba: u32,
    /// `SettingsPage.qml:198` (passed into `SettingsRow.secondaryText`).
    pub value_text_rgb: u32,
    /// Standalone `SettingsRow.qml:34` default fallback (`#b6c0c8` / `#7d8186`).
    pub row_fallback_value_text_rgb: u32,
    /// `SettingsPage.qml:197`.
    pub primary_text_rgb: u32,
    /// `SettingsRow.qml:304`.
    pub disabled_opacity: f32,
}

impl OriginalSliderPalette {
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                is_dark: true,
                track_rgb: 0x55_61_6B,
                fill_rgb: 0xB5_BD_C5,
                handle_rgb: 0xFF_FF_FF,
                handle_border_rgba: 0xFF_FF_FF_42,
                value_text_rgb: 0xD0_D8_E2,
                row_fallback_value_text_rgb: 0xB6_C0_C8,
                primary_text_rgb: 0xF2_F5_F7,
                disabled_opacity: DISABLED_OPACITY,
            }
        } else {
            Self {
                is_dark: false,
                track_rgb: 0xE5_E7_E9,
                fill_rgb: 0x58_63_6D,
                handle_rgb: 0xFF_FF_FF,
                handle_border_rgba: 0x00_00_00_24,
                value_text_rgb: 0x46_54_63,
                row_fallback_value_text_rgb: 0x7D_81_86,
                primary_text_rgb: 0x25_27_2A,
                disabled_opacity: DISABLED_OPACITY,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Geometry calculation (`ProgressBar.qml:42-65` + `SettingsRow.qml:237-259`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderGeometry {
    pub control_height: f32,
    pub track_width: f32,
    pub normalized: f32,
    pub track: Rect,
    pub fill: Rect,
    pub handle: Rect,
    pub handle_radius: f32,
}

/// Computes effective editor width (`206px` max, shrinking cleanly when narrower).
pub fn editor_width_for_container(container_width: f32) -> f32 {
    if !container_width.is_finite() || container_width <= 0.0 {
        return 0.0;
    }
    ROW_EDITOR_WIDTH.min(container_width)
}

/// Computes horizontal track width after reserving the `11px` gap and label width.
pub fn compute_track_width(editor_width: f32, value_label_width: f32) -> f32 {
    if !editor_width.is_finite() || !value_label_width.is_finite() {
        return 0.0;
    }
    (editor_width - SLIDER_VALUE_GAP - value_label_width.max(0.0)).max(0.0)
}

/// Exact horizontal `ProgressBar.qml:42-65` coordinates relative to the
/// `track_width × 18px` control box.
/// Handle intentionally overhangs by `±handle_width / 2` at `0.0` and `1.0`
/// (matching unclipped Qt Quick `Item`).
pub fn compute_slider_geometry(
    track_width: f32,
    normalized: f64,
    handle_width: f32,
    handle_height: f32,
) -> SliderGeometry {
    let w = if track_width.is_finite() {
        track_width.max(0.0)
    } else {
        0.0
    };
    let norm = if normalized.is_finite() {
        (normalized as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let hw = if handle_width.is_finite() {
        handle_width.max(0.0)
    } else {
        HANDLE_WIDTH_NORMAL
    };
    let hh = if handle_height.is_finite() {
        handle_height.max(0.0)
    } else {
        HANDLE_HEIGHT_NORMAL
    };

    let track_y = (SLIDER_CONTROL_HEIGHT - TRACK_HEIGHT) * 0.5;
    let fill_w = w * norm;
    let handle_x = w * norm - hw * 0.5;
    let handle_y = (track_y + TRACK_HEIGHT * 0.5 - hh * 0.5).min(SLIDER_CONTROL_HEIGHT);

    SliderGeometry {
        control_height: SLIDER_CONTROL_HEIGHT,
        track_width: w,
        normalized: norm,
        track: Rect {
            x: 0.0,
            y: track_y,
            width: w,
            height: TRACK_HEIGHT,
        },
        fill: Rect {
            x: 0.0,
            y: track_y,
            width: fill_w,
            height: TRACK_HEIGHT,
        },
        handle: Rect {
            x: handle_x,
            y: handle_y,
            width: hw,
            height: hh,
        },
        handle_radius: hh * 0.5,
    }
}

// ---------------------------------------------------------------------------
// Motion timing & cubic Bezier curve (`ProgressBar.qml:70-76`, `AppTheme.qml:80-86`)
// ---------------------------------------------------------------------------

/// `ProgressBar.qml:72`: `reducedMotion ? 0 : AppTheme.duration(baseMs)`.
pub fn effective_anim_duration_ms(
    base_ms: f32,
    motion_enabled: bool,
    bright_style: bool,
    reduced_motion: bool,
) -> f32 {
    if !motion_enabled || reduced_motion || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    let scale = if bright_style {
        BRIGHT_MOTION_SCALE
    } else {
        1.0
    };
    (base_ms * scale + 0.5).floor().max(0.0)
}

#[inline]
fn cubic_coord(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn cubic_deriv(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Evaluates CSS/Qt single-segment cubic Bezier `(0,0) -> (x1,y1) -> (x2,y2) -> (1,1)`.
pub fn cubic_bezier_ease(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if !t.is_finite() || t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    let mut u = t;
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..8 {
        let x = cubic_coord(u, x1, x2);
        let err = x - t;
        if err.abs() < 1.0e-5 {
            return cubic_coord(u, y1, y2);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = cubic_deriv(u, x1, x2);
        if d.abs() < 1.0e-6 {
            break;
        }
        let next = u - err / d;
        u = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let x = cubic_coord(mid, x1, x2);
        if (x - t).abs() < 1.0e-5 {
            return cubic_coord(mid, y1, y2);
        }
        if x < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_coord(0.5 * (lo + hi), y1, y2)
}

/// Exact `ProgressBar.qml:74` handle width curve `[0.23, 1, 0.32, 1]`.
pub fn handle_width_curve(t: f32) -> f32 {
    cubic_bezier_ease(
        t,
        HANDLE_BEZIER[0],
        HANDLE_BEZIER[1],
        HANDLE_BEZIER[2],
        HANDLE_BEZIER[3],
    )
}

/// Pure time-driven width transition that stops requesting frames the moment
/// it reaches its target (zero idle redraws).
#[derive(Clone, Debug, PartialEq)]
pub struct HandleWidthAnimator {
    current_width: f32,
    from_width: f32,
    target_width: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
}

impl HandleWidthAnimator {
    pub const fn new(initial: HandleSizeState) -> Self {
        let w = initial.target_width();
        Self {
            current_width: w,
            from_width: w,
            target_width: w,
            started_at_ms: None,
            duration_ms: 0.0,
        }
    }

    #[inline]
    pub const fn current_width(&self) -> f32 {
        self.current_width
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.started_at_ms.is_some()
    }

    /// Snaps immediately to `state` with no animation.
    pub fn snap(&mut self, state: HandleSizeState) {
        let w = state.target_width();
        self.current_width = w;
        self.from_width = w;
        self.target_width = w;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    /// Updates target width from the current interpolated position (continuous
    /// reversal without jumping). Returns `true` if a frame animation is active.
    pub fn set_target(
        &mut self,
        state: HandleSizeState,
        now_ms: f64,
        motion_enabled: bool,
        bright_style: bool,
        reduced_motion: bool,
    ) -> bool {
        let _ = self.advance(now_ms);
        let next = state.target_width();
        if (next - self.target_width).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (next - self.current_width).abs() < 1.0e-4 {
            self.target_width = next;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return false;
        }

        let dur = effective_anim_duration_ms(
            HANDLE_ANIM_BASE_MS,
            motion_enabled,
            bright_style,
            reduced_motion,
        );
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(state);
            return false;
        }
        self.from_width = self.current_width;
        self.target_width = next;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = dur;
        true
    }

    /// Advances animation to `now_ms`. Returns `(width, still_animating)`.
    pub fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        let Some(start) = self.started_at_ms else {
            return (self.current_width, false);
        };
        if self.duration_ms <= 0.0 || !now_ms.is_finite() {
            self.current_width = self.target_width;
            self.started_at_ms = None;
            return (self.current_width, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.current_width = self.target_width;
            self.started_at_ms = None;
            return (self.current_width, false);
        }
        let progress = handle_width_curve(elapsed / self.duration_ms);
        self.current_width = self.from_width + (self.target_width - self.from_width) * progress;
        (self.current_width, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_tokens_match_qml_light_and_dark() {
        let light = OriginalSliderPalette::for_theme(false);
        assert_eq!(light.track_rgb, 0xE5_E7_E9);
        assert_eq!(light.fill_rgb, 0x58_63_6D);
        assert_eq!(light.handle_rgb, 0xFF_FF_FF);
        assert_eq!(light.handle_border_rgba, 0x00_00_00_24);
        assert_eq!(light.value_text_rgb, 0x46_54_63);
        assert_eq!(light.row_fallback_value_text_rgb, 0x7D_81_86);
        assert_eq!(light.disabled_opacity, 0.5);

        let dark = OriginalSliderPalette::for_theme(true);
        assert_eq!(dark.track_rgb, 0x55_61_6B);
        assert_eq!(dark.fill_rgb, 0xB5_BD_C5);
        assert_eq!(dark.handle_rgb, 0xFF_FF_FF);
        assert_eq!(dark.handle_border_rgba, 0xFF_FF_FF_42);
        assert_eq!(dark.value_text_rgb, 0xD0_D8_E2);
        assert_eq!(dark.row_fallback_value_text_rgb, 0xB6_C0_C8);
        assert_eq!(dark.disabled_opacity, 0.5);
    }

    #[test]
    fn responsive_widths_and_progress_bar_geometry_match_qml() {
        assert_eq!(editor_width_for_container(120.0), 120.0);
        assert_eq!(editor_width_for_container(206.0), 206.0);
        assert_eq!(editor_width_for_container(360.0), 206.0);
        assert_eq!(editor_width_for_container(2560.0), 206.0);
        assert_eq!(editor_width_for_container(f32::NAN), 0.0);

        let track_w = compute_track_width(206.0, 35.0);
        assert_eq!(track_w, 160.0); // 206 - 11 - 35
        assert_eq!(compute_track_width(40.0, 50.0), 0.0);

        // Normal at 0.0: handle overhangs left by 7px, track centered at y=7.
        let g0 = compute_slider_geometry(160.0, 0.0, 14.0, 7.0);
        assert_eq!(g0.control_height, 18.0);
        assert_eq!(
            g0.track,
            Rect {
                x: 0.0,
                y: 7.0,
                width: 160.0,
                height: 4.0
            }
        );
        assert_eq!(g0.fill.width, 0.0);
        assert_eq!(
            g0.handle,
            Rect {
                x: -7.0,
                y: 5.5,
                width: 14.0,
                height: 7.0
            }
        );
        assert_eq!(g0.handle_radius, 3.5);

        // Hover at 0.5: handle 17x7 centered at x=80.
        let g_mid = compute_slider_geometry(160.0, 0.5, 17.0, 7.0);
        assert_eq!(g_mid.fill.width, 80.0);
        assert_eq!(
            g_mid.handle,
            Rect {
                x: 71.5,
                y: 5.5,
                width: 17.0,
                height: 7.0
            }
        );

        // Pressed at 1.0: handle 19x9 overhangs right by 9.5px (< 11px label gap).
        let g1 = compute_slider_geometry(160.0, 1.0, 19.0, 9.0);
        assert_eq!(g1.fill.width, 160.0);
        assert_eq!(
            g1.handle,
            Rect {
                x: 150.5,
                y: 4.5,
                width: 19.0,
                height: 9.0
            }
        );
        assert_eq!(g1.handle_radius, 4.5);
        assert!(g1.handle.x + g1.handle.width - g1.track.width < SLIDER_VALUE_GAP);

        // NaN normalized clamps to 0.
        let g_nan = compute_slider_geometry(160.0, f64::NAN, 14.0, 7.0);
        assert_eq!(g_nan.normalized, 0.0);
    }

    #[test]
    fn bezier_duration_and_handle_width_animator_converge_without_idle_frames() {
        assert_eq!(effective_anim_duration_ms(120.0, true, false, false), 120.0);
        assert_eq!(effective_anim_duration_ms(120.0, true, true, false), 86.0);
        assert_eq!(effective_anim_duration_ms(120.0, false, false, false), 0.0);
        assert_eq!(effective_anim_duration_ms(120.0, true, false, true), 0.0);

        assert_eq!(handle_width_curve(0.0), 0.0);
        assert_eq!(handle_width_curve(1.0), 1.0);
        let mid = handle_width_curve(0.3);
        assert!(mid > 0.7 && mid < 1.0, "expected fast ease-out, got {mid}");

        let mut anim = HandleWidthAnimator::new(HandleSizeState::Normal);
        assert_eq!(anim.current_width(), 14.0);
        assert!(!anim.is_animating());

        // Hover starts 120ms animation from 14 -> 17.
        assert!(anim.set_target(HandleSizeState::Hovered, 0.0, true, false, false));
        let (w_half, active) = anim.advance(36.0);
        assert!(active);
        assert!(w_half > 14.0 && w_half < 17.0);

        // Mid-flight reversal to Pressed starts from w_half (no snap).
        assert!(anim.set_target(HandleSizeState::Pressed, 36.0, true, false, false));
        let (w_start, active2) = anim.advance(36.0);
        assert!(active2);
        assert!((w_start - w_half).abs() < 1.0e-3);

        // Completion stops animation cleanly.
        let (w_done, active_done) = anim.advance(156.0);
        assert!(!active_done);
        assert_eq!(w_done, 19.0);
        assert!(!anim.is_animating());

        // Reduced motion snaps immediately with zero frames requested.
        assert!(!anim.set_target(HandleSizeState::Normal, 200.0, true, false, true));
        assert_eq!(anim.current_width(), 14.0);
        assert!(!anim.is_animating());
    }
}
