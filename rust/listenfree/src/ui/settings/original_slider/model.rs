//! Pure data model, original QML defaults/ranges, value stepping, and pointer/wheel
//! interaction state machine for ListenFree settings sliders:
//! - `lyrics.inactiveBlurStrength` (authorized extension, 100% preserves Qt radii)
//! - `lyrics.textSize` (`SettingsPage.qml:875`, `settings_schema.h:297-302`)
//! - `background.autoBlurPx` / `background.blur` (`SettingsPage.qml:855`, `settings_schema.h:45-56`)
//! - `background.mask` (`SettingsPage.qml:856`, `settings_schema.h:66-71`)
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 850, 855-856, 875)
//! - `music_player_desktop/components/SettingsRow.qml` (lines 42-47, 232-261, 304)
//! - `music_player_desktop/components/ProgressBar.qml` (lines 6-31, 78-99)
//! - `music_player_desktop/components/GlobalBackground.qml` (lines 19, 31-33)
//! - `src/qmlbridge/settings_schema.h` (lines 45-56, 66-82, 297-302)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use std::fmt;

/// Exact setting keys from `SettingsPage.qml:116, 855-856, 875` and `settings_schema.h`.
pub const KEY_LYRICS_TEXT_SIZE: &str = "lyrics.textSize";
pub const KEY_LYRICS_BLUR_STRENGTH: &str = "lyrics.inactiveBlurStrength";
pub const KEY_BACKGROUND_AUTO_BLUR_PX: &str = "background.autoBlurPx";
pub const KEY_BACKGROUND_BLUR: &str = "background.blur";
pub const KEY_BACKGROUND_MASK: &str = "background.mask";

/// Fallback window width in `SettingsPage.qml:855` (`page.Window.window ? width : 1066`).
/// `round(1066 * 0.03) == round(31.98) == 32`, matching `settings_schema.h:47`.
pub const FALLBACK_WINDOW_WIDTH_PX: f64 = 1066.0;
pub const AUTO_BLUR_WIDTH_RATIO: f64 = 0.03;

/// `SettingsPage.qml:855-856, 875` & `settings_schema.h`.
pub const LYRICS_TEXT_SIZE_DEFAULT: f64 = 28.0;
pub const LYRICS_TEXT_SIZE_MIN: f64 = 16.0;
pub const LYRICS_TEXT_SIZE_MAX: f64 = 48.0;
pub const LYRICS_TEXT_SIZE_STEP: f64 = 1.0;

pub const BACKGROUND_BLUR_DEFAULT: f64 = 56.0;
pub const BACKGROUND_BLUR_MIN: f64 = 0.0;
pub const BACKGROUND_BLUR_MAX: f64 = 192.0;
pub const BACKGROUND_BLUR_STEP: f64 = 1.0;

pub const BACKGROUND_MASK_DEFAULT: f64 = 0.0;
pub const BACKGROUND_MASK_MIN: f64 = 0.0;
pub const BACKGROUND_MASK_MAX: f64 = 100.0;
pub const BACKGROUND_MASK_STEP: f64 = 1.0;

/// Normalized mouse wheel step from `ProgressBar.qml:95`.
pub const WHEEL_NORMALIZED_STEP: f64 = 0.04;

/// JavaScript-compatible `Math.round` (rounds halves toward `+infinity`) used by
/// `SettingsRow.qml:46` and `SettingsPage.qml:855`.
#[inline]
fn js_round(x: f64) -> f64 {
    let rounded = (x + 0.5).floor();
    normalize_zero(rounded)
}

#[inline]
fn normalize_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// Original sliders and the user-approved lyric blur control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OriginalSliderKind {
    LyricTextSize,
    LyricBlurStrength,
    BackgroundBlur,
    BackgroundMask,
}

impl OriginalSliderKind {
    pub const ALL: [Self; 4] = [
        Self::LyricTextSize,
        Self::LyricBlurStrength,
        Self::BackgroundBlur,
        Self::BackgroundMask,
    ];

    /// Stable element ID slug shared across `AutoCover <-> Image <-> Color`
    /// transitions for the background blur row.
    pub const fn element_slug(self) -> &'static str {
        match self {
            Self::LyricTextSize => "lyrics-text-size",
            Self::LyricBlurStrength => "lyrics-inactive-blur-strength",
            Self::BackgroundBlur => "background-blur",
            Self::BackgroundMask => "background-mask",
        }
    }
}

/// Exact `background.type` values from `SettingsPage.qml:850` and
/// `settings_schema.h:72-82`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackgroundType {
    #[default]
    AutoCover,
    Image,
    Color,
    Video,
    Wallpaper,
}

impl BackgroundType {
    pub const ALL: [Self; 5] = [
        Self::AutoCover,
        Self::Image,
        Self::Color,
        Self::Video,
        Self::Wallpaper,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AutoCover => "AutoCover",
            Self::Image => "Image",
            Self::Color => "Color",
            Self::Video => "Video",
            Self::Wallpaper => "Wallpaper",
        }
    }

    /// Parses a persisted `background.type` value, falling back to `AutoCover`
    /// (`SettingsPage.qml:850` default).
    pub fn from_setting_str(raw: &str) -> Self {
        match raw {
            "Image" => Self::Image,
            "Color" => Self::Color,
            "Video" => Self::Video,
            "Wallpaper" => Self::Wallpaper,
            _ => Self::AutoCover,
        }
    }

    /// Dynamic setting key for the background blur slider (`SettingsPage.qml:855`).
    pub const fn blur_key(self) -> &'static str {
        match self {
            Self::AutoCover => KEY_BACKGROUND_AUTO_BLUR_PX,
            Self::Image | Self::Color | Self::Video | Self::Wallpaper => KEY_BACKGROUND_BLUR,
        }
    }

    /// Whether the background blur slider is interactive (`SettingsPage.qml:855`:
    /// `enabled: page.setting("background.type","AutoCover") !== "Color"`).
    pub const fn blur_enabled(self) -> bool {
        !matches!(self, Self::Color)
    }
}

/// Computes `background.autoBlurPx` default from window width (`SettingsPage.qml:855`).
/// Falls back to `1066 px` (`-> 32 px`) when width is absent, non-finite, or `<= 0`.
pub fn auto_blur_default_px(window_width_px: Option<f64>) -> f64 {
    let width = match window_width_px {
        Some(w) if w.is_finite() && w > 0.0 => w,
        _ => FALLBACK_WINDOW_WIDTH_PX,
    };
    js_round(width * AUTO_BLUR_WIDTH_RATIO).clamp(BACKGROUND_BLUR_MIN, BACKGROUND_BLUR_MAX)
}

/// Validation error returned when building a custom [`SliderSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderConfigError {
    NonFiniteRangeOrStep,
    InvertedRange,
    NegativeStep,
}

impl fmt::Display for SliderConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteRangeOrStep => f.write_str("slider range/step must be finite"),
            Self::InvertedRange => f.write_str("slider max must be >= min"),
            Self::NegativeStep => f.write_str("slider step must be >= 0"),
        }
    }
}

/// Complete specification for one original settings slider instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderSpec {
    pub kind: OriginalSliderKind,
    pub key: &'static str,
    pub default_value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub suffix: &'static str,
    pub enabled: bool,
}

impl SliderSpec {
    /// Original `lyrics.textSize` slider (`SettingsPage.qml:875`).
    pub const fn lyrics_text_size() -> Self {
        Self {
            kind: OriginalSliderKind::LyricTextSize,
            key: KEY_LYRICS_TEXT_SIZE,
            default_value: LYRICS_TEXT_SIZE_DEFAULT,
            min: LYRICS_TEXT_SIZE_MIN,
            max: LYRICS_TEXT_SIZE_MAX,
            step: LYRICS_TEXT_SIZE_STEP,
            suffix: " px",
            enabled: true,
        }
    }

    /// Original background blur slider (`SettingsPage.qml:855`).
    /// Switches between `background.autoBlurPx` (`AutoCover`) and
    /// `background.blur` (other types), and disables itself for `Color`.
    pub fn background_blur(background_type: BackgroundType, window_width_px: Option<f64>) -> Self {
        let default_value = match background_type {
            BackgroundType::AutoCover => auto_blur_default_px(window_width_px),
            BackgroundType::Image
            | BackgroundType::Color
            | BackgroundType::Video
            | BackgroundType::Wallpaper => BACKGROUND_BLUR_DEFAULT,
        };
        Self {
            kind: OriginalSliderKind::BackgroundBlur,
            key: background_type.blur_key(),
            default_value,
            min: BACKGROUND_BLUR_MIN,
            max: BACKGROUND_BLUR_MAX,
            step: BACKGROUND_BLUR_STEP,
            suffix: " px",
            enabled: background_type.blur_enabled(),
        }
    }

    /// Original `background.mask` slider (`SettingsPage.qml:856`).
    pub const fn background_mask() -> Self {
        Self {
            kind: OriginalSliderKind::BackgroundMask,
            key: KEY_BACKGROUND_MASK,
            default_value: BACKGROUND_MASK_DEFAULT,
            min: BACKGROUND_MASK_MIN,
            max: BACKGROUND_MASK_MAX,
            step: BACKGROUND_MASK_STEP,
            suffix: "%",
            enabled: true,
        }
    }

    /// Builds the original spec for `kind` given background type and optional window width.
    pub fn for_kind(
        kind: OriginalSliderKind,
        background_type: BackgroundType,
        window_width_px: Option<f64>,
    ) -> Self {
        match kind {
            OriginalSliderKind::LyricTextSize => Self::lyrics_text_size(),
            OriginalSliderKind::LyricBlurStrength => Self {
                kind,
                key: KEY_LYRICS_BLUR_STRENGTH,
                default_value: 100.0,
                min: 0.0,
                max: 200.0,
                step: 1.0,
                suffix: "%",
                enabled: true,
            },
            OriginalSliderKind::BackgroundBlur => {
                Self::background_blur(background_type, window_width_px)
            }
            OriginalSliderKind::BackgroundMask => Self::background_mask(),
        }
    }

    /// Constructs a validated spec for host-supplied ranges (still rejects
    /// non-finite bounds/steps, inverted ranges, or negative steps).
    #[allow(clippy::too_many_arguments)]
    pub fn custom(
        kind: OriginalSliderKind,
        key: &'static str,
        default_value: f64,
        min: f64,
        max: f64,
        step: f64,
        suffix: &'static str,
        enabled: bool,
    ) -> Result<Self, SliderConfigError> {
        if !min.is_finite() || !max.is_finite() || !step.is_finite() {
            return Err(SliderConfigError::NonFiniteRangeOrStep);
        }
        if max < min {
            return Err(SliderConfigError::InvertedRange);
        }
        if step < 0.0 {
            return Err(SliderConfigError::NegativeStep);
        }
        let mut spec = Self {
            kind,
            key,
            default_value: min,
            min,
            max,
            step,
            suffix,
            enabled,
        };
        spec.default_value = spec.clamp_and_step(default_value).unwrap_or(min);
        Ok(spec)
    }

    /// Maps `value` onto `[0.0, 1.0]` per `SettingsRow.qml:243`.
    /// Returns `0.0` when `max <= min` or input is non-finite.
    pub fn normalized(&self, value: f64) -> f64 {
        if !value.is_finite() || !self.min.is_finite() || !self.max.is_finite() {
            return 0.0;
        }
        let span = self.max - self.min;
        if span <= 0.0 {
            return 0.0;
        }
        normalize_zero(((value - self.min) / span).clamp(0.0, 1.0))
    }

    /// Mirrors `SettingsRow.qml:42-47` (`clampAndStep`).
    /// Explicitly rejects `NaN` and `±Infinity` by returning `None`.
    pub fn clamp_and_step(&self, raw: f64) -> Option<f64> {
        if !raw.is_finite() || !self.min.is_finite() || !self.max.is_finite() {
            return None;
        }
        if self.max < self.min || !self.step.is_finite() || self.step < 0.0 {
            return None;
        }
        let bounded = raw.clamp(self.min, self.max);
        let stepped = if self.step <= 0.0 {
            bounded
        } else {
            let steps = js_round((bounded - self.min) / self.step);
            (self.min + steps * self.step).clamp(self.min, self.max)
        };
        Some(normalize_zero(stepped))
    }

    /// Maps a normalized `[0.0, 1.0]` position back to a clamped/stepped value
    /// per `SettingsRow.qml:248`. Rejects `NaN` and `±Infinity`.
    pub fn value_from_normalized(&self, normalized: f64) -> Option<f64> {
        if !normalized.is_finite() {
            return None;
        }
        let t = normalized.clamp(0.0, 1.0);
        let raw = self.min + t * (self.max - self.min);
        self.clamp_and_step(raw)
    }

    /// Formats `value + suffix` (`SettingsRow.qml:256`) cleanly without `-0`
    /// or trailing `.0` for integer values.
    pub fn format_value(&self, value: f64) -> String {
        let valid = self.clamp_and_step(value).unwrap_or(self.default_value);
        let clean = normalize_zero(valid);
        if clean.fract() == 0.0 && clean.abs() < 1.0e15 {
            format!("{clean:.0}{}", self.suffix)
        } else {
            let mut s = format!("{clean:.4}");
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
            format!("{s}{}", self.suffix)
        }
    }
}

/// Host-injected state snapshot for one slider instance.
/// This component holds no storage or backend reference of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalSliderSnapshot {
    pub spec: SliderSpec,
    pub value: f64,
    pub background_type: BackgroundType,
    pub host_enabled: bool,
    pub unavailable_reason: Option<String>,
    pub dark_mode: bool,
    pub motion_enabled: bool,
    pub bright_motion_style: bool,
    pub reduced_motion: bool,
}

impl OriginalSliderSnapshot {
    /// Creates an honest unwired/default snapshot for a given slider kind.
    pub fn original_default(
        kind: OriginalSliderKind,
        background_type: BackgroundType,
        window_width_px: Option<f64>,
        dark_mode: bool,
    ) -> Self {
        let spec = SliderSpec::for_kind(kind, background_type, window_width_px);
        let value = spec.default_value;
        Self {
            spec,
            value,
            background_type,
            host_enabled: true,
            unavailable_reason: None,
            dark_mode,
            motion_enabled: true,
            bright_motion_style: false,
            reduced_motion: false,
        }
    }

    /// True only when both the host and the original QML condition allow editing.
    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.host_enabled && self.spec.enabled
    }

    /// True when animations are permitted (`AppTheme.motionEnabled && !reducedMotion`).
    #[inline]
    pub fn motion_active(&self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }
}

/// Explicit intent emitted to the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OriginalSliderIntent {
    /// Emitted live on pointer press, pointer drag (when stepped value changes),
    /// and mouse wheel. Release emits only InteractionEnded (QML commitOnRelease is false).
    ValueChanged {
        key: &'static str,
        value: f64,
        normalized: f64,
    },
    /// Emitted when an active drag finishes normally (`cancelled: false`) or is
    /// aborted due to disabling, key switch, lost capture, or host cancel (`cancelled: true`).
    InteractionEnded {
        key: &'static str,
        value: f64,
        normalized: f64,
        cancelled: bool,
    },
}

/// Fixed zero-allocation batch of intents from a single interaction event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderEffects {
    pub value_changed: Option<OriginalSliderIntent>,
    pub interaction_ended: Option<OriginalSliderIntent>,
}

impl SliderEffects {
    pub const EMPTY: Self = Self {
        value_changed: None,
        interaction_ended: None,
    };

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.value_changed.is_none() && self.interaction_ended.is_none()
    }

    pub fn into_iter(self) -> impl Iterator<Item = OriginalSliderIntent> {
        self.value_changed.into_iter().chain(self.interaction_ended)
    }
}

/// Visual state for handle sizing (`ProgressBar.qml:63-64`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HandleVisualState {
    #[default]
    Normal,
    Hovered,
    Pressed,
}

/// Device-independent interaction state machine mirroring `ProgressBar.qml`
/// + `SettingsRow.qml` live editing semantics.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderInteractionState {
    active_key: &'static str,
    enabled: bool,
    current_value: f64,
    current_normalized: f64,
    drag_value: f64,
    last_emitted_value: f64,
    hovered: bool,
    dragging: bool,
}

impl SliderInteractionState {
    pub fn new(snapshot: &OriginalSliderSnapshot) -> Self {
        let valid = snapshot
            .spec
            .clamp_and_step(snapshot.value)
            .unwrap_or(snapshot.spec.default_value);
        let current_normalized = snapshot.spec.normalized(valid);
        Self {
            active_key: snapshot.spec.key,
            enabled: snapshot.is_enabled(),
            current_value: valid,
            current_normalized,
            drag_value: valid,
            last_emitted_value: valid,
            hovered: false,
            dragging: false,
        }
    }

    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    #[inline]
    pub fn is_hovered(&self) -> bool {
        self.enabled && self.hovered
    }

    #[inline]
    pub fn current_value(&self) -> f64 {
        self.current_value
    }

    #[inline]
    pub fn display_value(&self) -> f64 {
        if self.dragging {
            self.drag_value
        } else {
            self.current_value
        }
    }

    #[inline]
    pub fn handle_visual_state(&self) -> HandleVisualState {
        if self.dragging {
            HandleVisualState::Pressed
        } else if self.enabled && self.hovered {
            HandleVisualState::Hovered
        } else {
            HandleVisualState::Normal
        }
    }

    /// Reconciles with a new host snapshot.
    /// If the slider key changed (e.g. `AutoCover -> Image`) or became disabled
    /// (e.g. `AutoCover -> Color`) during an active drag, cancels the drag and
    /// returns `InteractionEnded { cancelled: true }` for the previous key.
    pub fn sync_snapshot(
        &mut self,
        snapshot: &OriginalSliderSnapshot,
    ) -> Option<OriginalSliderIntent> {
        let next_enabled = snapshot.is_enabled();
        let key_changed = self.active_key != snapshot.spec.key;
        let disabled_now = self.enabled && !next_enabled;

        let cancelled = if self.dragging && (key_changed || disabled_now) {
            let old_key = self.active_key;
            let old_val = self.current_value;
            let old_norm = self.current_normalized;
            self.dragging = false;
            Some(OriginalSliderIntent::InteractionEnded {
                key: old_key,
                value: old_val,
                normalized: old_norm,
                cancelled: true,
            })
        } else {
            None
        };

        self.active_key = snapshot.spec.key;
        self.enabled = next_enabled;
        if !next_enabled {
            self.hovered = false;
        }

        if let Some(valid) = snapshot.spec.clamp_and_step(snapshot.value) {
            self.current_value = valid;
            self.current_normalized = snapshot.spec.normalized(valid);
            if !self.dragging {
                self.drag_value = valid;
                self.last_emitted_value = valid;
            }
        } else if key_changed {
            // Invalid value after switching keys falls back to the new spec default.
            let fallback = snapshot
                .spec
                .clamp_and_step(snapshot.spec.default_value)
                .unwrap_or(snapshot.spec.min);
            self.current_value = fallback;
            self.current_normalized = snapshot.spec.normalized(fallback);
            self.drag_value = fallback;
            self.last_emitted_value = fallback;
        }

        cancelled
    }

    /// Updates pointer hover state. Returns `true` if effective visual hover changed.
    pub fn set_hovered(&mut self, hovered: bool) -> bool {
        let next = self.enabled && hovered;
        if self.hovered == next {
            return false;
        }
        self.hovered = next;
        true
    }

    /// Handles primary pointer down inside the control hitbox (`ProgressBar.qml:84`).
    /// Emits `ValueChanged` immediately when the stepped value differs from current.
    pub fn pointer_down(&mut self, local_x: f64, width: f64, spec: &SliderSpec) -> SliderEffects {
        if !self.enabled {
            return SliderEffects::EMPTY;
        }
        let Some(next) = pointer_to_value(local_x, width, spec) else {
            return SliderEffects::EMPTY;
        };
        let baseline = if self.dragging {
            self.last_emitted_value
        } else {
            self.current_value
        };
        self.dragging = true;
        self.hovered = true;
        self.drag_value = next;
        self.last_emitted_value = next;

        if next != baseline {
            SliderEffects {
                value_changed: Some(OriginalSliderIntent::ValueChanged {
                    key: spec.key,
                    value: next,
                    normalized: spec.normalized(next),
                }),
                interaction_ended: None,
            }
        } else {
            SliderEffects::EMPTY
        }
    }

    /// Handles pointer move while dragging (`ProgressBar.qml:85`).
    /// Cancels cleanly if OS lost button capture (`primary_button_pressed == false`)
    /// or if the slider is no longer enabled.
    pub fn pointer_move(
        &mut self,
        local_x: f64,
        width: f64,
        primary_button_pressed: bool,
        spec: &SliderSpec,
    ) -> SliderEffects {
        if !self.dragging {
            return SliderEffects::EMPTY;
        }
        if !self.enabled || !primary_button_pressed {
            return SliderEffects {
                value_changed: None,
                interaction_ended: self.cancel_drag(spec),
            };
        }
        let Some(next) = pointer_to_value(local_x, width, spec) else {
            return SliderEffects::EMPTY;
        };
        self.drag_value = next;
        if next != self.last_emitted_value {
            self.last_emitted_value = next;
            SliderEffects {
                value_changed: Some(OriginalSliderIntent::ValueChanged {
                    key: spec.key,
                    value: next,
                    normalized: spec.normalized(next),
                }),
                interaction_ended: None,
            }
        } else {
            SliderEffects::EMPTY
        }
    }

    /// Handles primary pointer release (`ProgressBar.qml:86-92`).
    /// Always emits `InteractionEnded { cancelled: false }` when a drag was active.
    pub fn pointer_up(
        &mut self,
        _local_x: f64,
        _width: f64,
        hovered_after: bool,
        spec: &SliderSpec,
    ) -> SliderEffects {
        if !self.dragging {
            return SliderEffects::EMPTY;
        }
        if !self.enabled {
            return SliderEffects {
                value_changed: None,
                interaction_ended: self.cancel_drag(spec),
            };
        }
        // QML ProgressBar commits on press/move in SettingsRow; release
        // must not synthesize a new position absent a move.
        let final_value = self.drag_value;
        self.drag_value = final_value;
        self.dragging = false;
        self.hovered = hovered_after;

        SliderEffects {
            value_changed: None,
            interaction_ended: Some(OriginalSliderIntent::InteractionEnded {
                key: spec.key,
                value: final_value,
                normalized: spec.normalized(final_value),
                cancelled: false,
            }),
        }
    }

    /// Handles mouse wheel scroll (`ProgressBar.qml:93-98`).
    /// Steps normalized value by `±0.04`, then clamps and steps via [`SliderSpec::clamp_and_step`].
    /// Pure horizontal scrolls (`delta_y == 0.0`) and non-finite deltas are ignored.
    pub fn wheel(&mut self, delta_y: f64, spec: &SliderSpec) -> SliderEffects {
        if !self.enabled || !delta_y.is_finite() || delta_y == 0.0 {
            return SliderEffects::EMPTY;
        }
        let base_value = self.display_value();
        let base_norm = spec.normalized(base_value);
        let step_delta = if delta_y > 0.0 {
            WHEEL_NORMALIZED_STEP
        } else {
            -WHEEL_NORMALIZED_STEP
        };
        let next_norm = (base_norm + step_delta).clamp(0.0, 1.0);
        let Some(next_value) = spec.value_from_normalized(next_norm) else {
            return SliderEffects::EMPTY;
        };
        if next_value == base_value {
            return SliderEffects::EMPTY;
        }
        if self.dragging {
            self.drag_value = next_value;
            self.last_emitted_value = next_value;
        }
        SliderEffects {
            value_changed: Some(OriginalSliderIntent::ValueChanged {
                key: spec.key,
                value: next_value,
                normalized: spec.normalized(next_value),
            }),
            interaction_ended: None,
        }
    }

    /// Aborts any active drag without emitting a value change.
    pub fn cancel_drag(&mut self, spec: &SliderSpec) -> Option<OriginalSliderIntent> {
        if !self.dragging {
            return None;
        }
        self.dragging = false;
        self.drag_value = self.current_value;
        self.last_emitted_value = self.current_value;
        Some(OriginalSliderIntent::InteractionEnded {
            key: spec.key,
            value: self.current_value,
            normalized: spec.normalized(self.current_value),
            cancelled: true,
        })
    }
}

fn pointer_to_value(local_x: f64, width: f64, spec: &SliderSpec) -> Option<f64> {
    if !local_x.is_finite() || !width.is_finite() || width <= 0.0 {
        return None;
    }
    // Mirrors ProgressBar.qml:28 (`Math.max(0, Math.min(1, px / Math.max(1, width)))`).
    let normalized = (local_x / width.max(1.0)).clamp(0.0, 1.0);
    spec.value_from_normalized(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_strength_slider_uses_qml_wheel_and_retains_disabled_value() {
        let mut snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::LyricBlurStrength, BackgroundType::Color, None, false,
        );
        assert_eq!(snap.spec.format_value(snap.value), "100%");
        assert_eq!(snap.spec.clamp_and_step(101.5), Some(102.0));
        assert_eq!(snap.spec.clamp_and_step(-1.0), Some(0.0));
        assert_eq!(snap.spec.clamp_and_step(201.0), Some(200.0));
        let mut state = SliderInteractionState::new(&snap);
        assert!(matches!(state.wheel(1.0, &snap.spec).value_changed,
            Some(OriginalSliderIntent::ValueChanged { key: "lyrics.inactiveBlurStrength", value: 108.0, .. })
        ));
        snap.value = 108.0;
        snap.host_enabled = false;
        state.sync_snapshot(&snap);
        assert!(state.wheel(-1.0, &snap.spec).is_empty());
        assert_eq!(state.current_value(), 108.0);
    }

    #[test]
    fn original_defaults_ranges_and_keys_match_qml_and_schema() {
        let lyrics = SliderSpec::lyrics_text_size();
        assert_eq!(lyrics.key, "lyrics.textSize");
        assert_eq!(lyrics.default_value, 28.0);
        assert_eq!(lyrics.min, 16.0);
        assert_eq!(lyrics.max, 48.0);
        assert_eq!(lyrics.step, 1.0);
        assert_eq!(lyrics.suffix, " px");
        assert!(lyrics.enabled);
        assert_eq!(lyrics.format_value(28.0), "28 px");

        let auto_default = SliderSpec::background_blur(BackgroundType::AutoCover, None);
        assert_eq!(auto_default.key, "background.autoBlurPx");
        assert_eq!(auto_default.default_value, 32.0); // round(1066 * 0.03)
        assert_eq!(auto_default.min, 0.0);
        assert_eq!(auto_default.max, 192.0);
        assert_eq!(auto_default.step, 1.0);
        assert_eq!(auto_default.suffix, " px");
        assert!(auto_default.enabled);

        let auto_2560 = SliderSpec::background_blur(BackgroundType::AutoCover, Some(2560.0));
        assert_eq!(auto_2560.default_value, 77.0); // round(76.8)
        let auto_1920 = SliderSpec::background_blur(BackgroundType::AutoCover, Some(1920.0));
        assert_eq!(auto_1920.default_value, 58.0); // round(57.6)
        let auto_huge = SliderSpec::background_blur(BackgroundType::AutoCover, Some(10_000.0));
        assert_eq!(auto_huge.default_value, 192.0); // clamped
        assert_eq!(auto_blur_default_px(Some(f64::NAN)), 32.0);
        assert_eq!(auto_blur_default_px(Some(-100.0)), 32.0);
        assert_eq!(auto_blur_default_px(Some(0.0)), 32.0);

        for bg in [
            BackgroundType::Image,
            BackgroundType::Video,
            BackgroundType::Wallpaper,
        ] {
            let s = SliderSpec::background_blur(bg, Some(2560.0));
            assert_eq!(s.key, "background.blur");
            assert_eq!(s.default_value, 56.0);
            assert!(s.enabled);
        }
        let color_blur = SliderSpec::background_blur(BackgroundType::Color, Some(2560.0));
        assert_eq!(color_blur.key, "background.blur");
        assert_eq!(color_blur.default_value, 56.0);
        assert!(!color_blur.enabled);

        let mask = SliderSpec::background_mask();
        assert_eq!(mask.key, "background.mask");
        assert_eq!(mask.default_value, 0.0);
        assert_eq!(mask.min, 0.0);
        assert_eq!(mask.max, 100.0);
        assert_eq!(mask.step, 1.0);
        assert_eq!(mask.suffix, "%");
        assert!(mask.enabled);
        assert_eq!(mask.format_value(0.0), "0%");
    }

    #[test]
    fn background_type_round_trips_and_defaults_to_auto_cover() {
        for bg in BackgroundType::ALL {
            assert_eq!(BackgroundType::from_setting_str(bg.as_str()), bg);
        }
        assert_eq!(
            BackgroundType::from_setting_str("Unknown"),
            BackgroundType::AutoCover
        );
    }

    #[test]
    fn clamp_round_and_nan_rejection() {
        let lyrics = SliderSpec::lyrics_text_size();
        assert_eq!(lyrics.clamp_and_step(f64::NAN), None);
        assert_eq!(lyrics.clamp_and_step(f64::INFINITY), None);
        assert_eq!(lyrics.clamp_and_step(f64::NEG_INFINITY), None);
        assert_eq!(lyrics.value_from_normalized(f64::NAN), None);
        assert_eq!(lyrics.value_from_normalized(f64::INFINITY), None);
        assert_eq!(lyrics.normalized(f64::NAN), 0.0);
        assert_eq!(lyrics.normalized(f64::INFINITY), 0.0);

        assert_eq!(lyrics.clamp_and_step(-5.0), Some(16.0));
        assert_eq!(lyrics.clamp_and_step(100.0), Some(48.0));
        assert_eq!(lyrics.clamp_and_step(27.49), Some(27.0));
        assert_eq!(lyrics.clamp_and_step(27.5), Some(28.0)); // JS Math.round half up
        assert_eq!(lyrics.normalized(28.0), 0.375);

        let zero_span = SliderSpec::custom(
            OriginalSliderKind::BackgroundMask,
            "test.fixed",
            5.0,
            5.0,
            5.0,
            1.0,
            "",
            true,
        )
        .unwrap();
        assert_eq!(zero_span.normalized(5.0), 0.0);
        assert_eq!(zero_span.value_from_normalized(0.75), Some(5.0));

        assert_eq!(
            SliderSpec::custom(
                OriginalSliderKind::BackgroundMask,
                "bad",
                0.0,
                f64::NAN,
                10.0,
                1.0,
                "",
                true
            ),
            Err(SliderConfigError::NonFiniteRangeOrStep)
        );
        assert_eq!(
            SliderSpec::custom(
                OriginalSliderKind::BackgroundMask,
                "bad",
                0.0,
                10.0,
                5.0,
                1.0,
                "",
                true
            ),
            Err(SliderConfigError::InvertedRange)
        );
        assert_eq!(
            SliderSpec::custom(
                OriginalSliderKind::BackgroundMask,
                "bad",
                0.0,
                0.0,
                10.0,
                -1.0,
                "",
                true
            ),
            Err(SliderConfigError::NegativeStep)
        );
    }

    #[test]
    fn non_integer_step_clamps_without_overshoot_and_formats_cleanly() {
        let spec = SliderSpec::custom(
            OriginalSliderKind::BackgroundMask,
            "test.frac",
            0.0,
            0.0,
            1.0,
            0.3,
            "",
            true,
        )
        .unwrap();
        let v1 = spec.clamp_and_step(0.99).unwrap();
        let v2 = spec.clamp_and_step(1.0).unwrap();
        assert!((v1 - 0.9).abs() < 1.0e-12, "got {v1}");
        assert!((v2 - 0.9).abs() < 1.0e-12, "got {v2}");
        assert_eq!(spec.format_value(0.3), "0.3");
        assert_eq!(spec.format_value(-0.0), "0");
    }

    #[test]
    fn drag_bounds_live_emission_and_release() {
        let snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundMask,
            BackgroundType::AutoCover,
            Some(1066.0),
            false,
        );
        let spec = snap.spec;
        let mut st = SliderInteractionState::new(&snap);

        // Press at 50% emits immediately (0 -> 50).
        let down = st.pointer_down(80.0, 160.0, &spec);
        assert_eq!(
            down.value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "background.mask",
                value: 50.0,
                normalized: 0.5,
            })
        );
        assert!(st.is_dragging());
        assert_eq!(st.handle_visual_state(), HandleVisualState::Pressed);

        // Dragging within the same integer step does not spam duplicate intents.
        let micro = st.pointer_move(80.4, 160.0, true, &spec);
        assert!(micro.is_empty());

        // Dragging outside left clamps to 0.
        let left = st.pointer_move(-40.0, 160.0, true, &spec);
        assert_eq!(
            left.value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "background.mask",
                value: 0.0,
                normalized: 0.0,
            })
        );

        // Dragging outside right clamps to 100.
        let right = st.pointer_move(250.0, 160.0, true, &spec);
        assert_eq!(
            right.value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "background.mask",
                value: 100.0,
                normalized: 1.0,
            })
        );

        // Release outside hitbox drops hover and emits InteractionEnded.
        let up = st.pointer_up(0.0, 160.0, false, &spec);
        assert_eq!(up.value_changed, None);
        assert_eq!(
            up.interaction_ended,
            Some(OriginalSliderIntent::InteractionEnded {
                key: "background.mask",
                value: 100.0,
                normalized: 1.0,
                cancelled: false,
            })
        );
        assert!(!st.is_dragging());
        assert!(!st.is_hovered());
        assert_eq!(st.handle_visual_state(), HandleVisualState::Normal);
    }

    #[test]
    fn wheel_steps_normalized_004_clamps_and_ignores_horizontal_or_nan() {
        let lyrics_snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::LyricTextSize,
            BackgroundType::AutoCover,
            Some(1066.0),
            false,
        );
        let mut lyrics_state = SliderInteractionState::new(&lyrics_snap);
        assert!(lyrics_state.wheel(0.0, &lyrics_snap.spec).is_empty());
        assert!(lyrics_state.wheel(f64::NAN, &lyrics_snap.spec).is_empty());
        // 28 -> norm 0.375 + 0.04 = 0.415 -> 16 + 0.415*32 = 29.28 -> 29 px
        assert_eq!(
            lyrics_state.wheel(1.0, &lyrics_snap.spec).value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "lyrics.textSize",
                value: 29.0,
                normalized: (29.0 - 16.0) / 32.0,
            })
        );
        // 28 -> norm 0.375 - 0.04 = 0.335 -> 16 + 0.335*32 = 26.72 -> 27 px
        assert_eq!(
            lyrics_state.wheel(-1.0, &lyrics_snap.spec).value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "lyrics.textSize",
                value: 27.0,
                normalized: (27.0 - 16.0) / 32.0,
            })
        );

        let blur_snap = OriginalSliderSnapshot {
            value: 0.0,
            ..OriginalSliderSnapshot::original_default(
                OriginalSliderKind::BackgroundBlur,
                BackgroundType::Image,
                Some(1066.0),
                true,
            )
        };
        let mut blur_state = SliderInteractionState::new(&blur_snap);
        // Already at min: scrolling down emits nothing.
        assert!(blur_state.wheel(-1.0, &blur_snap.spec).is_empty());
        // 0 + 0.04 * 192 = 7.68 -> 8 px
        assert_eq!(
            blur_state.wheel(1.0, &blur_snap.spec).value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "background.blur",
                value: 8.0,
                normalized: 8.0 / 192.0,
            })
        );

        let mask_snap = OriginalSliderSnapshot {
            value: 98.0,
            ..OriginalSliderSnapshot::original_default(
                OriginalSliderKind::BackgroundMask,
                BackgroundType::AutoCover,
                Some(1066.0),
                false,
            )
        };
        let mut mask_state = SliderInteractionState::new(&mask_snap);
        // 98 + 4% clamps to 100%
        assert_eq!(
            mask_state.wheel(1.0, &mask_snap.spec).value_changed,
            Some(OriginalSliderIntent::ValueChanged {
                key: "background.mask",
                value: 100.0,
                normalized: 1.0,
            })
        );
    }

    #[test]
    fn disabled_and_autocover_to_color_switch_cancel_drag_and_block_intents() {
        let auto_snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundBlur,
            BackgroundType::AutoCover,
            Some(1066.0),
            false,
        );
        let mut st = SliderInteractionState::new(&auto_snap);
        let _ = st.pointer_down(100.0, 160.0, &auto_snap.spec);
        assert!(st.is_dragging());

        // Switching AutoCover -> Color switches key and disables slider mid-drag.
        let color_snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundBlur,
            BackgroundType::Color,
            Some(1066.0),
            false,
        );
        let cancelled = st.sync_snapshot(&color_snap);
        assert_eq!(
            cancelled,
            Some(OriginalSliderIntent::InteractionEnded {
                key: "background.autoBlurPx",
                value: 32.0,
                normalized: 32.0 / 192.0,
                cancelled: true,
            })
        );
        assert!(!st.is_dragging());
        assert!(!st.is_hovered());
        assert_eq!(st.display_value(), 56.0);
        assert!(!st.set_hovered(true));
        assert!(st.pointer_down(50.0, 160.0, &color_snap.spec).is_empty());
        assert!(
            st.pointer_move(80.0, 160.0, true, &color_snap.spec)
                .is_empty()
        );
        assert!(
            st.pointer_up(80.0, 160.0, true, &color_snap.spec)
                .is_empty()
        );
        assert!(st.wheel(1.0, &color_snap.spec).is_empty());
    }

    #[test]
    fn autocover_to_image_switches_key_and_cancels_inflight_drag() {
        let auto_snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundBlur,
            BackgroundType::AutoCover,
            Some(1920.0),
            true,
        );
        let mut st = SliderInteractionState::new(&auto_snap);
        assert_eq!(st.display_value(), 58.0);
        let _ = st.pointer_down(120.0, 160.0, &auto_snap.spec);
        assert!(st.is_dragging());

        let image_snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundBlur,
            BackgroundType::Image,
            Some(1920.0),
            true,
        );
        let cancelled = st.sync_snapshot(&image_snap);
        assert_eq!(
            cancelled,
            Some(OriginalSliderIntent::InteractionEnded {
                key: "background.autoBlurPx",
                value: 58.0,
                normalized: 58.0 / 192.0,
                cancelled: true,
            })
        );
        assert!(!st.is_dragging());
        assert_eq!(st.display_value(), 56.0);
    }

    #[test]
    fn lost_capture_and_explicit_cancel_drop_drag_without_value_change() {
        let snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::LyricTextSize,
            BackgroundType::AutoCover,
            Some(1066.0),
            false,
        );
        let mut st = SliderInteractionState::new(&snap);
        let _ = st.pointer_down(160.0, 160.0, &snap.spec);
        assert_eq!(st.display_value(), 48.0);

        // Lost button capture cancels drag cleanly without emitting ValueChanged.
        let lost = st.pointer_move(20.0, 160.0, false, &snap.spec);
        assert_eq!(lost.value_changed, None);
        assert_eq!(
            lost.interaction_ended,
            Some(OriginalSliderIntent::InteractionEnded {
                key: "lyrics.textSize",
                value: 28.0,
                normalized: 0.375,
                cancelled: true,
            })
        );
        assert!(!st.is_dragging());
        assert_eq!(st.display_value(), 28.0);

        // Explicit cancel when active and no-op when idle.
        assert_eq!(st.cancel_drag(&snap.spec), None);
        let _ = st.pointer_down(0.0, 160.0, &snap.spec);
        assert_eq!(
            st.cancel_drag(&snap.spec),
            Some(OriginalSliderIntent::InteractionEnded {
                key: "lyrics.textSize",
                value: 28.0,
                normalized: 0.375,
                cancelled: true,
            })
        );
        assert_eq!(st.display_value(), 28.0);
    }

    #[test]
    fn pointer_nan_and_zero_width_are_rejected() {
        let snap = OriginalSliderSnapshot::original_default(
            OriginalSliderKind::BackgroundMask,
            BackgroundType::AutoCover,
            Some(1066.0),
            false,
        );
        let mut st = SliderInteractionState::new(&snap);
        assert!(st.pointer_down(f64::NAN, 160.0, &snap.spec).is_empty());
        assert!(st.pointer_down(50.0, 0.0, &snap.spec).is_empty());
        assert!(st.pointer_down(50.0, -10.0, &snap.spec).is_empty());
        assert!(st.pointer_down(50.0, f64::NAN, &snap.spec).is_empty());
        assert!(!st.is_dragging());

        // Host NaN snapshot value is ignored, keeping the last valid value.
        let mut bad_snap = snap.clone();
        bad_snap.value = f64::NAN;
        assert_eq!(st.sync_snapshot(&bad_snap), None);
        assert_eq!(st.display_value(), 0.0);
    }
}
