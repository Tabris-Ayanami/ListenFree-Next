//! Pure original ListenFree semantics for lyric alignment, current-line anchor,
//! active-line emphasis scale/weight, inactive-blur conditions/parameters,
//! spring scrolling gating/parameters/stagger, and wrapped word-flow line
//! alignment.
//!
//! Read-only source of truth
//! (`ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (L875–880)
//! - `music_player_desktop/pages/NowPlayingPage.qml` (L488–502)
//! - `music_player_desktop/components/LyricsPanel.qml`
//!   (L15–23, L73–88, L121–148, L150–213, L270–285, L298, L335–455, L458–495, L662)
//! - `src/qmlbridge/settings_schema.h` (L238–296, L477–480)
//! - `src/qmlbridge/spring_value.h` (L7–86; damped oscillator parameters and
//!   analytic solver following AMLL `utils/spring.ts`, pushkine MIT attribution)
//! - `music_player_desktop/components/AppTheme.qml` (L80–86)
//!
//! Boundaries and non-goals:
//! - Standard library only (Rust 2024); zero GPUI or external crate dependencies,
//!   so this module compiles standalone via
//!   `rustc --edition=2024 --test -D warnings`.
//! - Does NOT duplicate `src/ui/immersive/listenfree_layout.rs::compute_lyric_scroll_target`;
//!   anchor helpers only return the original viewport ratio (`0.30 / 0.50 / 0.70`).
//! - Does NOT estimate glyph widths; word-flow alignment consumes real shaped
//!   token/line advances provided by the caller in device-independent logical px.
//! - `lyrics.inactiveBlurEnabled` only computes original QML conditions and
//!   parameter descriptors; it does NOT render, simulate, or claim blur is complete.
//! - Does NOT modify existing font size, translation, romanization, word-timing,
//!   or color interfaces.
//! - Zero heap allocations in all evaluation and callback-based layout helpers;
//!   `*_into` helpers reuse caller-owned buffers.

/// Exact setting key from `SettingsPage.qml:876` and `settings_schema.h:238`.
pub const KEY_LYRICS_ALIGNMENT: &str = "lyrics.alignment";
/// Exact setting key from `SettingsPage.qml:877` and `settings_schema.h:256`.
pub const KEY_LYRICS_CURRENT_LINE_ANCHOR: &str = "lyrics.currentLineAnchor";
/// Exact setting key from `SettingsPage.qml:878` and `settings_schema.h:265`.
pub const KEY_LYRICS_CURRENT_LINE_SCALE: &str = "lyrics.currentLineScaleEnabled";
/// Exact setting key from `SettingsPage.qml:879` and `settings_schema.h:269`.
pub const KEY_LYRICS_INACTIVE_BLUR: &str = "lyrics.inactiveBlurEnabled";
/// Exact setting key from `SettingsPage.qml:880` and `settings_schema.h:293`.
pub const KEY_LYRICS_SPRING_SCROLLING: &str = "lyrics.springScrollingEnabled";

/// Schema/QML defaults (`SettingsPage.qml:876–880`, `settings_schema.h:238–296`).
pub const DEFAULT_LYRICS_ALIGNMENT: LyricAlignment = LyricAlignment::Center;
pub const DEFAULT_LYRICS_CURRENT_LINE_ANCHOR: LyricLineAnchor = LyricLineAnchor::Center;
pub const DEFAULT_LYRICS_CURRENT_LINE_SCALE: bool = true;
pub const DEFAULT_LYRICS_INACTIVE_BLUR: bool = true;
pub const DEFAULT_LYRICS_SPRING_SCROLLING: bool = true;

/// `LyricsPanel.qml:163–170` viewport vertical anchor ratios.
pub const ANCHOR_RATIO_UPPER: f32 = 0.30;
pub const ANCHOR_RATIO_CENTER: f32 = 0.50;
pub const ANCHOR_RATIO_LOWER: f32 = 0.70;

/// `LyricsPanel.qml:444` active/inactive primary-block scale targets (`100` / `97`).
pub const CURRENT_LINE_SCALE_ACTIVE: f32 = 1.0;
pub const CURRENT_LINE_SCALE_INACTIVE: f32 = 0.97;
pub const CURRENT_LINE_SCALE_ACTIVE_PERCENT: f32 = 100.0;
pub const CURRENT_LINE_SCALE_INACTIVE_PERCENT: f32 = 97.0;

/// Numeric font weights corresponding to Qt `Font.DemiBold` (`LyricsPanel.qml:454`)
/// and `Font.Normal` (`LyricsPanel.qml:663`).
pub const PRIMARY_FONT_WEIGHT_DEMI_BOLD: u16 = 600;
pub const SECONDARY_FONT_WEIGHT_NORMAL: u16 = 400;

/// `LyricsPanel.qml:404–422` inactive-row blur parameters (descriptor only).
pub const INACTIVE_BLUR_MAX_PX: f32 = 8.0;
pub const INACTIVE_BLUR_DISTANCE_CAP: f32 = 5.0;
pub const INACTIVE_BLUR_COMPACT_BREAKPOINT_PX: f32 = 1024.0;
pub const INACTIVE_BLUR_COMPACT_FACTOR: f32 = 0.8;
pub const INACTIVE_BLUR_LAYER_THRESHOLD: f32 = 0.001;
pub const INACTIVE_BLUR_ENTER_DURATION_MS: u32 = 180;
pub const INACTIVE_BLUR_EXIT_DURATION_MS: u32 = 400;

/// `LyricsPanel.qml:446` scale spring constants (`mass: 2; stiffness: 100; damping: 25`).
pub const SCALE_SPRING_STIFFNESS: f64 = 100.0;
pub const SCALE_SPRING_DAMPING: f64 = 25.0;
pub const SCALE_SPRING_MASS: f64 = 2.0;

/// `LyricsPanel.qml:78–88, 356` line-scroll spring constants.
pub const LINE_SPRING_MASS: f64 = 0.9;
pub const LINE_SPRING_SEEK_STIFFNESS: f64 = 90.0;
pub const LINE_SPRING_SEEK_DAMPING: f64 = 15.0;
pub const LINE_SPRING_TAIL_STIFFNESS: f64 = 140.0;
pub const LINE_SPRING_TAIL_DAMPING: f64 = 22.0;
pub const LINE_SPRING_BASE_STIFFNESS: f64 = 170.0;
pub const LINE_SPRING_STIFFNESS_SPAN: f64 = 50.0;
pub const LINE_SPRING_GAP_MIN_MS: f64 = 100.0;
pub const LINE_SPRING_GAP_MAX_MS: f64 = 800.0;
pub const LINE_SPRING_GAP_EXPONENT: f64 = 0.2;
pub const LINE_SPRING_DAMPING_FACTOR: f64 = 2.2;

/// `LyricsPanel.qml:205–213` stagger accumulation constants.
pub const ROW_STAGGER_INITIAL_STEP_MS: f64 = 50.0;
pub const ROW_STAGGER_DECAY_DIVISOR: f64 = 1.05;
const ROW_STAGGER_MAX_DECAY_STEPS: usize = 1024;

/// `LyricsPanel.qml:318, 391–392, 429–432` spacing/padding reference constants (logical px).
pub const LYRIC_ROW_HORIZONTAL_MARGIN_PX: f32 = 18.0;
pub const LYRIC_ROW_VERTICAL_PADDING_PX: f32 = 28.0;
pub const LYRIC_ROW_MIN_HEIGHT_PX: f32 = 72.0;
pub const LYRIC_ROW_LINE_SPACING_PX: f32 = 7.0;
pub const LYRIC_LIST_ITEM_SPACING_PX: f32 = 18.0;

/// `LyricsPanel.qml:284–285, 298` user browse/wheel timing and delta constants.
pub const RETURN_TO_FOCUS_DELAY_MS: u32 = 5000;
pub const WHEEL_SETTLE_DELAY_MS: u32 = 150;
pub const WHEEL_ANGLE_STEP_PX: f32 = 64.0;

/// `src/qmlbridge/spring_value.h:70, 83` numerical floors and convergence epsilon.
pub const SPRING_MIN_MASS: f64 = 0.01;
pub const SPRING_MIN_STIFFNESS: f64 = 0.01;
pub const SPRING_SETTLE_EPSILON: f64 = 0.02;

/// Small logical-pixel tolerance preventing spurious wrapping from float sum rounding.
const FLOW_WRAP_EPSILON_PX: f32 = 1e-4;
/// Tolerance when bucketing positioned tokens sharing the same visual line baseline `y`.
const POSITIONED_LINE_Y_EPSILON_PX: f32 = 0.01;

#[inline]
fn clean_non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Original `lyrics.alignment` enum (`SettingsPage.qml:876`, `settings_schema.h:238–246`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LyricAlignment {
    Left,
    #[default]
    Center,
    Right,
}

impl LyricAlignment {
    /// Original option order from `SettingsPage.qml:876`.
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    /// Exact persisted string value from `settings_schema.h:241–245`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }

    /// Strict case-sensitive parser matching `settings_schema.h:241–245`.
    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw {
            "Left" => Some(Self::Left),
            "Center" => Some(Self::Center),
            "Right" => Some(Self::Right),
            _ => None,
        }
    }

    /// Lossy case-insensitive parser matching `LyricsPanel.qml:150–161`.
    /// Unknown or empty values fall back to `Center`.
    pub fn parse_lossy(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("left") {
            Self::Left
        } else if trimmed.eq_ignore_ascii_case("right") {
            Self::Right
        } else {
            Self::Center
        }
    }

    /// Horizontal transform-origin fraction matching `LyricsPanel.qml:441`
    /// (`Left -> 0.0`, `Center -> 0.5`, `Right -> 1.0`).
    pub const fn transform_origin_x_ratio(self) -> f32 {
        match self {
            Self::Left => 0.0,
            Self::Center => 0.5,
            Self::Right => 1.0,
        }
    }

    /// Horizontal start offset for `content_width` inside `container_width`,
    /// matching `LyricsPanel.qml:464, 482–483`. Non-finite and negative inputs
    /// clamp to `0.0`.
    pub fn offset_in_container(self, container_width: f32, content_width: f32) -> f32 {
        let free =
            (clean_non_negative(container_width) - clean_non_negative(content_width)).max(0.0);
        match self {
            Self::Left => 0.0,
            Self::Center => free * 0.5,
            Self::Right => free,
        }
    }
}

/// Original `lyrics.currentLineAnchor` enum (`SettingsPage.qml:877`,
/// `settings_schema.h:256–264`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LyricLineAnchor {
    #[default]
    Center,
    Upper,
    Lower,
}

impl LyricLineAnchor {
    /// Original option order from `SettingsPage.qml:877`.
    pub const ALL: [Self; 3] = [Self::Center, Self::Upper, Self::Lower];

    /// Exact persisted string value from `settings_schema.h:259–263`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Center => "Center",
            Self::Upper => "Upper",
            Self::Lower => "Lower",
        }
    }

    /// Strict case-sensitive parser matching `settings_schema.h:259–263`.
    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw {
            "Center" => Some(Self::Center),
            "Upper" => Some(Self::Upper),
            "Lower" => Some(Self::Lower),
            _ => None,
        }
    }

    /// Lossy case-insensitive parser matching `LyricsPanel.qml:163–170`.
    /// Unknown or empty values fall back to `Center`.
    pub fn parse_lossy(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("upper") {
            Self::Upper
        } else if trimmed.eq_ignore_ascii_case("lower") {
            Self::Lower
        } else {
            Self::Center
        }
    }

    /// Original viewport anchor ratio (`Upper -> 0.30`, `Center -> 0.50`, `Lower -> 0.70`),
    /// designed to feed directly into `listenfree_layout::compute_lyric_scroll_target`.
    pub const fn ratio(self) -> f32 {
        match self {
            Self::Upper => ANCHOR_RATIO_UPPER,
            Self::Center => ANCHOR_RATIO_CENTER,
            Self::Lower => ANCHOR_RATIO_LOWER,
        }
    }
}

/// Subset of original lyric presentation settings owned by Issue #75.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LyricPresentationSettings {
    pub alignment: LyricAlignment,
    pub current_line_anchor: LyricLineAnchor,
    pub current_line_scale_enabled: bool,
    pub inactive_blur_enabled: bool,
    pub spring_scrolling_enabled: bool,
}

impl Default for LyricPresentationSettings {
    fn default() -> Self {
        Self {
            alignment: DEFAULT_LYRICS_ALIGNMENT,
            current_line_anchor: DEFAULT_LYRICS_CURRENT_LINE_ANCHOR,
            current_line_scale_enabled: DEFAULT_LYRICS_CURRENT_LINE_SCALE,
            inactive_blur_enabled: DEFAULT_LYRICS_INACTIVE_BLUR,
            spring_scrolling_enabled: DEFAULT_LYRICS_SPRING_SCROLLING,
        }
    }
}

impl LyricPresentationSettings {
    /// Original anchor ratio corresponding to `self.current_line_anchor`.
    pub const fn anchor_ratio(&self) -> f32 {
        self.current_line_anchor.ratio()
    }
}

/// Combine global `ui.motionEnabled` (`SettingsPage.qml:880`, `AppTheme.qml:80–86`)
/// with OS/window reduced-motion preference.
#[inline]
pub const fn effective_reduced_motion(
    ui_motion_enabled: bool,
    system_reduced_motion: bool,
) -> bool {
    !ui_motion_enabled || system_reduced_motion
}

/// Input parameters for [`resolve_current_line_emphasis`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LyricEmphasisInput {
    pub scale_enabled: bool,
    pub playing: bool,
    pub is_current: bool,
    pub alignment: LyricAlignment,
    pub animation_active: bool,
    pub ui_motion_enabled: bool,
    pub system_reduced_motion: bool,
    pub near_viewport: bool,
}

/// Emphasis scale/weight intent for a lyric row's primary block (`primaryBlock`).
///
/// Matches `LyricsPanel.qml:440–447, 454, 663`:
/// - `scale_target` applies ONLY to `primaryBlock` (not `translationLine`).
/// - Active emphasis adjusts scale (`100%` vs `97%`) and preserves the original
///   weights (`600` primary, `400` secondary).
/// - `scaleSpring.enabled` depends on `animation_active && !effective_reduced_motion && near_viewport`
///   and intentionally does NOT depend on `lyrics.springScrollingEnabled`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricEmphasisState {
    pub scale_target: f32,
    pub scale_target_percent: f32,
    pub transform_origin_x_ratio: f32,
    pub primary_font_weight: u16,
    pub secondary_font_weight: u16,
    pub scale_spring_enabled: bool,
    pub scale_spring: LyricSpringParams,
}

/// Compute original current-line emphasis semantics (`LyricsPanel.qml:441–447`).
pub const fn resolve_current_line_emphasis(input: LyricEmphasisInput) -> LyricEmphasisState {
    let unscaled = !input.scale_enabled || !input.playing || input.is_current;
    let (scale_target, scale_target_percent) = if unscaled {
        (CURRENT_LINE_SCALE_ACTIVE, CURRENT_LINE_SCALE_ACTIVE_PERCENT)
    } else {
        (
            CURRENT_LINE_SCALE_INACTIVE,
            CURRENT_LINE_SCALE_INACTIVE_PERCENT,
        )
    };
    let reduced = effective_reduced_motion(input.ui_motion_enabled, input.system_reduced_motion);
    LyricEmphasisState {
        scale_target,
        scale_target_percent,
        transform_origin_x_ratio: input.alignment.transform_origin_x_ratio(),
        primary_font_weight: PRIMARY_FONT_WEIGHT_DEMI_BOLD,
        secondary_font_weight: SECONDARY_FONT_WEIGHT_NORMAL,
        scale_spring_enabled: input.animation_active && !reduced && input.near_viewport,
        scale_spring: LyricSpringParams::SCALE_DEFAULT,
    }
}

/// Easing curve selector from `LyricsPanel.qml:412`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricBlurEasing {
    OutCubic,
    Linear,
}

/// Input parameters for [`evaluate_inactive_blur`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricInactiveBlurInput {
    pub inactive_blur_enabled: bool,
    pub row_index: usize,
    pub focus_line_index: Option<usize>,
    pub panel_width: f32,
    /// Only continuous touch/drag/pixel-wheel browsing disables blur (`LyricsPanel.qml:404`,
    /// `tst_classic_lyrics.qml:119`). Discrete mouse-wheel browsing keeps blur active.
    pub touch_browsing: bool,
    pub panel_visible: bool,
    pub animation_active: bool,
    pub ui_motion_enabled: bool,
    pub system_reduced_motion: bool,
    pub near_viewport: bool,
}

/// Original QML conditions and parameters for `lyrics.inactiveBlurEnabled`
/// (`LyricsPanel.qml:404–422`).
///
/// NOTE: This struct describes parameters/gating ONLY. Actual GPU blur rendering
/// and fallback opacity when performance degrades are handled separately by Dot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricInactiveBlurIntent {
    /// Normalized `MultiEffect.blur` value in `[0.0, 0.625]`.
    pub normalized_amount: f32,
    /// Equivalent blur radius in logical px (`normalized_amount * 8.0`, in `[0.0, 5.0]`).
    pub radius_px: f32,
    /// Original `MultiEffect.blurMax` constant (`8.0`).
    pub max_radius_px: f32,
    /// Original `layer.enabled` gate (`LyricsPanel.qml:417`).
    pub layer_enabled: bool,
    /// Transition duration (`0`, `180`, or `400` ms; `LyricsPanel.qml:411`).
    pub transition_duration_ms: u32,
    /// Transition easing curve (`OutCubic` incoming, `Linear` outgoing).
    pub transition_easing: LyricBlurEasing,
}

/// Evaluate original inactive-row blur conditions and parameters (`LyricsPanel.qml:404–422`).
/// Does NOT perform or simulate blur rendering.
pub fn evaluate_inactive_blur(input: LyricInactiveBlurInput) -> LyricInactiveBlurIntent {
    let is_current = input.focus_line_index == Some(input.row_index);
    let normalized_amount = if !input.inactive_blur_enabled || is_current || input.touch_browsing {
        0.0
    } else {
        let weighted_distance = match input.focus_line_index {
            Some(focus) => {
                let abs_diff = input.row_index.abs_diff(focus);
                let bias = if input.row_index < focus { 2 } else { 1 };
                abs_diff.saturating_add(bias)
            }
            // Mirrors QML `focusLineIndex === -1` where `index < -1` is always false.
            None => input.row_index.saturating_add(2),
        };
        let width_factor = if input.panel_width.is_finite()
            && input.panel_width >= 0.0
            && input.panel_width <= INACTIVE_BLUR_COMPACT_BREAKPOINT_PX
        {
            INACTIVE_BLUR_COMPACT_FACTOR
        } else {
            1.0
        };
        let scaled = (weighted_distance as f32) * width_factor;
        scaled.min(INACTIVE_BLUR_DISTANCE_CAP) / INACTIVE_BLUR_MAX_PX
    };
    let reduced = effective_reduced_motion(input.ui_motion_enabled, input.system_reduced_motion);
    let transition_duration_ms = if reduced || !input.animation_active {
        0
    } else if is_current {
        INACTIVE_BLUR_ENTER_DURATION_MS
    } else {
        INACTIVE_BLUR_EXIT_DURATION_MS
    };
    let transition_easing = if is_current {
        LyricBlurEasing::OutCubic
    } else {
        LyricBlurEasing::Linear
    };
    let layer_enabled = input.panel_visible
        && input.animation_active
        && input.inactive_blur_enabled
        && input.near_viewport
        && normalized_amount > INACTIVE_BLUR_LAYER_THRESHOLD;

    LyricInactiveBlurIntent {
        normalized_amount,
        radius_px: normalized_amount * INACTIVE_BLUR_MAX_PX,
        max_radius_px: INACTIVE_BLUR_MAX_PX,
        layer_enabled,
        transition_duration_ms,
        transition_easing,
    }
}

/// Original `LyricsPanel.qml` layout reasons (`L73–74, L126, L134, L136–148, L197`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LyricLayoutReason {
    #[default]
    Geometry,
    Playback,
    Seek,
    Snap,
    Wheel,
    Continuous,
}

impl LyricLayoutReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Geometry => "geometry",
            Self::Playback => "playback",
            Self::Seek => "seek",
            Self::Snap => "snap",
            Self::Wheel => "wheel",
            Self::Continuous => "continuous",
        }
    }
}

/// Coalesce queued layout reasons within a single event turn (`LyricsPanel.qml:136–143`).
///
/// `Seek` always wins; `Playback` is preserved over a subsequent `Geometry` update
/// so font/delegate layout notifications do not cancel playback row stagger.
#[inline]
pub const fn coalesce_layout_reason(
    pending: LyricLayoutReason,
    incoming: LyricLayoutReason,
) -> LyricLayoutReason {
    if !matches!(pending, LyricLayoutReason::Seek)
        && (!matches!(incoming, LyricLayoutReason::Geometry)
            || !matches!(pending, LyricLayoutReason::Playback))
    {
        incoming
    } else {
        pending
    }
}

/// Reason why `positionCurrentLine` returns early (`LyricsPanel.qml:173–176`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricScrollSkipReason {
    NoCurrentLine,
    NoViewport,
    UserInteracting,
}

/// Input parameters for [`plan_lyric_scroll`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricScrollInput {
    pub current_line_index: Option<usize>,
    pub line_count: usize,
    pub viewport_height: f32,
    pub anchor: LyricLineAnchor,
    pub dragging: bool,
    pub flicking: bool,
    pub browsing: bool,
    /// `true` when the active line delegate is currently realized (`!distant` at
    /// `LyricsPanel.qml:179`).
    pub current_line_realized: bool,
    pub requested_reason: LyricLayoutReason,
    pub spring_scrolling_enabled: bool,
    pub ui_motion_enabled: bool,
    pub system_reduced_motion: bool,
    pub animation_active: bool,
}

/// Scroll-positioning intent emitted by [`plan_lyric_scroll`].
///
/// Intentionally omits scroll-offset math: pass `anchor_ratio` into
/// `src/ui/immersive/listenfree_layout.rs::compute_lyric_scroll_target`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LyricScrollPlan {
    Skip(LyricScrollSkipReason),
    Position {
        anchor_ratio: f32,
        resolved_reason: LyricLayoutReason,
        use_instant_range_jump: bool,
        spring_enabled: bool,
        stagger_enabled: bool,
    },
}

/// Evaluate original `positionCurrentLine` gating and motion mode (`LyricsPanel.qml:172–203, 360, 386`).
pub fn plan_lyric_scroll(input: LyricScrollInput) -> LyricScrollPlan {
    let Some(idx) = input.current_line_index else {
        return LyricScrollPlan::Skip(LyricScrollSkipReason::NoCurrentLine);
    };
    if idx >= input.line_count {
        return LyricScrollPlan::Skip(LyricScrollSkipReason::NoCurrentLine);
    }
    if !input.viewport_height.is_finite() || input.viewport_height <= 0.0 {
        return LyricScrollPlan::Skip(LyricScrollSkipReason::NoViewport);
    }
    if input.dragging || input.flicking || input.browsing {
        return LyricScrollPlan::Skip(LyricScrollSkipReason::UserInteracting);
    }

    let distant = !input.current_line_realized;
    let resolved_reason = if distant {
        LyricLayoutReason::Snap
    } else {
        input.requested_reason
    };
    let reduced = effective_reduced_motion(input.ui_motion_enabled, input.system_reduced_motion);
    let spring_enabled = input.animation_active
        && input.spring_scrolling_enabled
        && !reduced
        && !matches!(
            resolved_reason,
            LyricLayoutReason::Snap | LyricLayoutReason::Continuous
        );
    let stagger_enabled = spring_enabled && matches!(resolved_reason, LyricLayoutReason::Playback);

    LyricScrollPlan::Position {
        anchor_ratio: input.anchor.ratio(),
        resolved_reason,
        use_instant_range_jump: distant,
        spring_enabled,
        stagger_enabled,
    }
}

/// Per-row spring/stagger dispatch mode (`LyricsPanel.qml:358–387`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricRowMotionMode {
    /// Settle straight to target with no spring (`snap`, `continuous`, reduced motion,
    /// animations disabled, spring setting disabled, not ready, list moving, or off-viewport).
    SnapImmediate,
    /// Commit target to spring immediately without stagger delay (`geometry`, `seek`, `wheel`).
    SpringImmediate,
    /// Delay spring commit by `stagger_delay_ms` (`playback` with spring active).
    SpringStaggered,
}

/// Input parameters for [`resolve_row_motion`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LyricRowMotionInput {
    pub ready: bool,
    pub near_viewport: bool,
    pub list_moving: bool,
    pub animation_active: bool,
    pub spring_scrolling_enabled: bool,
    pub ui_motion_enabled: bool,
    pub system_reduced_motion: bool,
    pub layout_reason: LyricLayoutReason,
    pub row_index: usize,
    pub first_visible_line: usize,
    pub focus_line_index: Option<usize>,
}

/// Per-row motion plan matching `LyricsPanel.qml:358–387`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricRowMotionPlan {
    pub mode: LyricRowMotionMode,
    pub spring_enabled: bool,
    pub stagger_delay_ms: f64,
}

/// Compute per-row spring enabling and stagger delay (`LyricsPanel.qml:205–213, 358–387`).
pub fn resolve_row_motion(input: LyricRowMotionInput) -> LyricRowMotionPlan {
    let reduced = effective_reduced_motion(input.ui_motion_enabled, input.system_reduced_motion);
    let spring_enabled = input.ready
        && input.animation_active
        && input.spring_scrolling_enabled
        && !reduced
        && !matches!(
            input.layout_reason,
            LyricLayoutReason::Snap | LyricLayoutReason::Continuous
        )
        && !input.list_moving
        && input.near_viewport;

    if !spring_enabled {
        return LyricRowMotionPlan {
            mode: LyricRowMotionMode::SnapImmediate,
            spring_enabled: false,
            stagger_delay_ms: 0.0,
        };
    }

    if matches!(input.layout_reason, LyricLayoutReason::Playback) {
        LyricRowMotionPlan {
            mode: LyricRowMotionMode::SpringStaggered,
            spring_enabled: true,
            stagger_delay_ms: compute_row_stagger_delay_ms(
                input.first_visible_line,
                input.focus_line_index,
                input.row_index,
            ),
        }
    } else {
        LyricRowMotionPlan {
            mode: LyricRowMotionMode::SpringImmediate,
            spring_enabled: true,
            stagger_delay_ms: 0.0,
        }
    }
}

/// Cumulative stagger delay in milliseconds (`LyricsPanel.qml:205–213`).
///
/// Steps accumulate `50 ms` per row from `first_visible_line` up to `row_index`,
/// dividing the step by `1.05` starting at `focus_line_index`.
pub fn compute_row_stagger_delay_ms(
    first_visible_line: usize,
    focus_line_index: Option<usize>,
    row_index: usize,
) -> f64 {
    if row_index <= first_visible_line {
        return 0.0;
    }
    let before_end = match focus_line_index {
        Some(focus) => focus.min(row_index),
        None => first_visible_line,
    };
    let before_count = before_end.saturating_sub(first_visible_line);
    let mut delay_ms = (before_count as f64) * ROW_STAGGER_INITIAL_STEP_MS;
    let after_start = first_visible_line.max(before_end);
    let after_count = row_index.saturating_sub(after_start);
    let mut step = ROW_STAGGER_INITIAL_STEP_MS;
    for _ in 0..after_count.min(ROW_STAGGER_MAX_DECAY_STEPS) {
        delay_ms += step;
        step /= ROW_STAGGER_DECAY_DIVISOR;
    }
    delay_ms
}

/// Second-order damped oscillator coefficients (`src/qmlbridge/spring_value.h`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricSpringParams {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

impl LyricSpringParams {
    /// `LyricsPanel.qml:446` scale spring (`mass: 2; stiffness: 100; damping: 25`).
    pub const SCALE_DEFAULT: Self = Self {
        stiffness: SCALE_SPRING_STIFFNESS,
        damping: SCALE_SPRING_DAMPING,
        mass: SCALE_SPRING_MASS,
    };

    /// `LyricsPanel.qml:83, 88, 356` seek/fallback line spring.
    pub const LINE_SEEK: Self = Self {
        stiffness: LINE_SPRING_SEEK_STIFFNESS,
        damping: LINE_SPRING_SEEK_DAMPING,
        mass: LINE_SPRING_MASS,
    };

    /// `LyricsPanel.qml:81–82, 88, 356` tail-line release spring.
    pub const LINE_TAIL: Self = Self {
        stiffness: LINE_SPRING_TAIL_STIFFNESS,
        damping: LINE_SPRING_TAIL_DAMPING,
        mass: LINE_SPRING_MASS,
    };
}

/// Input parameters for [`compute_line_spring_params`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricLineSpringInput {
    pub seeking: bool,
    pub current_line_time_ms: Option<f64>,
    pub previous_line_time_ms: Option<f64>,
    pub is_last_line: bool,
    pub last_word_end_ms: Option<f64>,
    pub render_position_ms: f64,
}

/// Compute `lineSpringStiffness`, `lineSpringDamping`, and `mass` (`LyricsPanel.qml:78–88, 356`).
pub fn compute_line_spring_params(input: LyricLineSpringInput) -> LyricSpringParams {
    if input.is_last_line
        && input.render_position_ms.is_finite()
        && let Some(end_ms) = input.last_word_end_ms
        && end_ms.is_finite()
        && input.render_position_ms >= end_ms
    {
        return LyricSpringParams::LINE_TAIL;
    }

    if input.seeking {
        return LyricSpringParams::LINE_SEEK;
    }

    let (Some(curr_ms), Some(prev_ms)) = (input.current_line_time_ms, input.previous_line_time_ms)
    else {
        return LyricSpringParams::LINE_SEEK;
    };
    if !curr_ms.is_finite() || !prev_ms.is_finite() {
        return LyricSpringParams::LINE_SEEK;
    }
    let gap = curr_ms - prev_ms;
    if !gap.is_finite() || gap <= 0.0 {
        return LyricSpringParams::LINE_SEEK;
    }

    let clamped_gap = gap.clamp(LINE_SPRING_GAP_MIN_MS, LINE_SPRING_GAP_MAX_MS);
    let normalized =
        (clamped_gap - LINE_SPRING_GAP_MIN_MS) / (LINE_SPRING_GAP_MAX_MS - LINE_SPRING_GAP_MIN_MS);
    let stiffness = LINE_SPRING_BASE_STIFFNESS
        + LINE_SPRING_STIFFNESS_SPAN * (1.0 - normalized).powf(LINE_SPRING_GAP_EXPONENT);
    let damping = LINE_SPRING_DAMPING_FACTOR * stiffness.sqrt();
    LyricSpringParams {
        stiffness,
        damping,
        mass: LINE_SPRING_MASS,
    }
}

/// Analytic velocity-preserving damped spring mirroring
/// `ListenFree-desktop/src/qmlbridge/spring_value.h` (AMLL `utils/spring.ts`,
/// pushkine MIT attribution). Sampling-rate independent across 60/90/120/165 Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricSpringState {
    value: f64,
    target: f64,
    velocity: f64,
    params: LyricSpringParams,
    initialized: bool,
    enabled: bool,
    running: bool,
}

impl LyricSpringState {
    pub const fn new(params: LyricSpringParams, enabled: bool) -> Self {
        Self {
            value: 0.0,
            target: 0.0,
            velocity: 0.0,
            params,
            initialized: false,
            enabled,
            running: false,
        }
    }

    pub const fn value(&self) -> f64 {
        self.value
    }

    pub const fn target(&self) -> f64 {
        self.target
    }

    pub const fn velocity(&self) -> f64 {
        self.velocity
    }

    pub const fn running(&self) -> bool {
        self.running
    }

    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if !enabled {
            self.settle();
        }
    }

    /// Retarget continuously while preserving current value and velocity.
    /// Non-finite targets or coefficients are ignored (`spring_value.h:40`).
    pub fn retarget(&mut self, target: f64, params: LyricSpringParams) {
        if !target.is_finite()
            || !params.stiffness.is_finite()
            || !params.damping.is_finite()
            || !params.mass.is_finite()
        {
            return;
        }
        self.params = params;
        if self.target == target && self.initialized {
            return;
        }
        self.target = target;
        if !self.enabled || !self.initialized {
            self.initialized = true;
            self.settle();
        } else {
            self.running = true;
        }
    }

    /// Advance the oscillator by `dt_seconds`. Returns `true` when `value` updated;
    /// returns `false` when already settled or given non-positive/non-finite `dt_seconds`
    /// so callers stop submitting idle frames.
    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        if !self.running || !self.enabled || !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return false;
        }
        let m = self.params.mass.max(SPRING_MIN_MASS);
        let k = self.params.stiffness.max(SPRING_MIN_STIFFNESS);
        let a = self.params.damping.max(0.0) / (2.0 * m);
        let x = self.value - self.target;
        let v = self.velocity;
        let w2 = k / m;
        let discriminant = w2 - a * a;
        if discriminant <= 0.0 {
            let w = w2.sqrt();
            let b = v + w * x;
            let decay = (-w * dt_seconds).exp();
            self.value = self.target + (x + b * dt_seconds) * decay;
            self.velocity = (v - w * b * dt_seconds) * decay;
        } else {
            let w = discriminant.sqrt();
            let b = (v + a * x) / w;
            let c = (w * dt_seconds).cos();
            let s = (w * dt_seconds).sin();
            let decay = (-a * dt_seconds).exp();
            let position = x * c + b * s;
            self.value = self.target + decay * position;
            self.velocity = decay * (-a * position - x * w * s + b * w * c);
        }

        if (self.value - self.target).abs() < SPRING_SETTLE_EPSILON
            && self.velocity.abs() < SPRING_SETTLE_EPSILON
        {
            self.settle();
        }
        true
    }

    #[inline]
    fn settle(&mut self) {
        self.running = false;
        self.value = self.target;
        self.velocity = 0.0;
    }
}

/// Inner horizontal width of `primaryBlock` inside a lyric row
/// (`LyricsPanel.qml:429–430`: 18 px left/right margins).
#[inline]
pub fn primary_block_width(row_width: f32) -> f32 {
    (clean_non_negative(row_width) - 2.0 * LYRIC_ROW_HORIZONTAL_MARGIN_PX).max(0.0)
}

/// Outer `wordFlow` container dimensions and position inside `primaryBlock`
/// (`LyricsPanel.qml:463–464`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordFlowBox {
    pub width: f32,
    pub offset_x: f32,
}

/// Compute `wordFlow.width` and `wordFlow.x` from the real shaped single-line
/// advance width (`lineMetrics.advanceWidth`) without estimating glyph widths.
///
/// Mirrors `LyricsPanel.qml:463–464`:
/// - `width = min(block_width, ceil(measured_line_advance) + 1.0)` for finite
///   positive advances (`block_width` for `+inf`, `0.0` for `<= 0` or `NaN`).
/// - `offset_x = alignment.offset_in_container(block_width, width)`.
pub fn compute_word_flow_box(
    block_width: f32,
    measured_line_advance: f32,
    alignment: LyricAlignment,
) -> WordFlowBox {
    let bw = clean_non_negative(block_width);
    if bw == 0.0 {
        return WordFlowBox {
            width: 0.0,
            offset_x: 0.0,
        };
    }
    let width = if measured_line_advance.is_infinite() && measured_line_advance.is_sign_positive() {
        bw
    } else if measured_line_advance.is_finite() && measured_line_advance > 0.0 {
        bw.min(measured_line_advance.ceil() + 1.0)
    } else {
        0.0
    };
    WordFlowBox {
        width,
        offset_x: alignment.offset_in_container(bw, width),
    }
}

/// One wrapped visual line of word-timed tokens inside `wordFlow`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordFlowLine {
    /// Half-open token index range `[token_start, token_end)`.
    pub token_start: usize,
    pub token_end: usize,
    /// Sum of clamped token advances on this visual line.
    pub used_width: f32,
    /// Remaining horizontal space inside `wordFlow.width` (`max(0, flow_width - used_width)`).
    pub free_width: f32,
    /// Per-line horizontal offset inside `wordFlow` (`LyricsPanel.qml:482–483`).
    pub line_offset_x: f32,
    /// Total horizontal offset inside `primaryBlock` (`flow_box.offset_x + line_offset_x`).
    pub total_offset_x: f32,
}

/// Zero-allocation wrapped word-flow line aligner (`LyricsPanel.qml:463–486`).
///
/// Consumes real shaped token advances via `advance_of` and the shaped
/// single-line advance `measured_line_advance` (never estimates glyph widths).
/// If `measured_line_advance` is missing (`<= 0.0` or `NaN`) while tokens have
/// positive measured advances, the box width falls back to `min(block_width, sum)`.
pub fn wrap_word_flow_lines_by<T>(
    block_width: f32,
    measured_line_advance: f32,
    alignment: LyricAlignment,
    tokens: &[T],
    advance_of: impl Fn(&T) -> f32,
    mut on_line: impl FnMut(WordFlowLine),
) -> WordFlowBox {
    let bw = clean_non_negative(block_width);
    if tokens.is_empty() {
        return WordFlowBox {
            width: 0.0,
            offset_x: 0.0,
        };
    }

    let flow_box = if bw == 0.0 {
        WordFlowBox {
            width: 0.0,
            offset_x: 0.0,
        }
    } else if (measured_line_advance.is_finite() && measured_line_advance > 0.0)
        || (measured_line_advance.is_infinite() && measured_line_advance.is_sign_positive())
    {
        compute_word_flow_box(bw, measured_line_advance, alignment)
    } else {
        let mut measured_sum = 0.0_f32;
        for token in tokens {
            measured_sum += clean_non_negative(advance_of(token));
        }
        compute_word_flow_box(bw, measured_sum, alignment)
    };

    let flow_width = flow_box.width;
    let mut line_start = 0usize;
    let mut used_width = 0.0_f32;

    for (idx, token) in tokens.iter().enumerate() {
        let token_w = clean_non_negative(advance_of(token)).min(flow_width);
        let has_tokens = idx > line_start;
        if has_tokens && used_width + token_w > flow_width + FLOW_WRAP_EPSILON_PX {
            let free_width = (flow_width - used_width).max(0.0);
            let line_offset_x = alignment.offset_in_container(flow_width, used_width);
            on_line(WordFlowLine {
                token_start: line_start,
                token_end: idx,
                used_width,
                free_width,
                line_offset_x,
                total_offset_x: flow_box.offset_x + line_offset_x,
            });
            line_start = idx;
            used_width = token_w;
        } else {
            used_width += token_w;
        }
    }

    let free_width = (flow_width - used_width).max(0.0);
    let line_offset_x = alignment.offset_in_container(flow_width, used_width);
    on_line(WordFlowLine {
        token_start: line_start,
        token_end: tokens.len(),
        used_width,
        free_width,
        line_offset_x,
        total_offset_x: flow_box.offset_x + line_offset_x,
    });

    flow_box
}

/// Convenience wrapper over [`wrap_word_flow_lines_by`] that reuses caller-owned `out`.
pub fn wrap_word_flow_lines_into(
    block_width: f32,
    measured_line_advance: f32,
    alignment: LyricAlignment,
    token_advances: &[f32],
    out: &mut Vec<WordFlowLine>,
) -> WordFlowBox {
    out.clear();
    wrap_word_flow_lines_by(
        block_width,
        measured_line_advance,
        alignment,
        token_advances,
        |&advance| advance,
        |line| out.push(line),
    )
}

/// Positioned word token geometry produced by an external Flow/text shaper
/// (`LyricsPanel.qml:469–486`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedWordToken {
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

/// Post-positioning per-visual-line alignment matching `LyricsPanel.qml:469–486`.
///
/// Groups tokens sharing the same visual baseline `y` (within `0.01 px`), finds each
/// line's rightmost edge `max(x + width)`, and writes the horizontal alignment offset
/// for each token into `out_offsets`. Reuses `out_offsets` and `scratch_lines`
/// `(line_y, max_end_x)` to avoid steady-state allocations.
///
/// Non-finite tokens receive offset `0.0` without polluting neighboring lines.
pub fn align_positioned_word_lines_into(
    flow_width: f32,
    alignment: LyricAlignment,
    tokens: &[PositionedWordToken],
    out_offsets: &mut Vec<f32>,
    scratch_lines: &mut Vec<(f32, f32)>,
) {
    out_offsets.clear();
    scratch_lines.clear();
    if tokens.is_empty() {
        return;
    }

    let container = clean_non_negative(flow_width);
    out_offsets.resize(tokens.len(), 0.0);

    for token in tokens {
        if !token.x.is_finite() || !token.y.is_finite() {
            continue;
        }
        let end_x = (token.x + clean_non_negative(token.width)).max(0.0);
        let y = if token.y == 0.0 { 0.0 } else { token.y };
        if let Some((_, max_end)) = scratch_lines
            .iter_mut()
            .find(|(line_y, _)| (*line_y - y).abs() <= POSITIONED_LINE_Y_EPSILON_PX)
        {
            if end_x > *max_end {
                *max_end = end_x;
            }
        } else {
            scratch_lines.push((y, end_x));
        }
    }

    for (idx, token) in tokens.iter().enumerate() {
        if !token.x.is_finite() || !token.y.is_finite() {
            out_offsets[idx] = 0.0;
            continue;
        }
        let y = if token.y == 0.0 { 0.0 } else { token.y };
        if let Some((_, max_end)) = scratch_lines
            .iter()
            .find(|(line_y, _)| (*line_y - y).abs() <= POSITIONED_LINE_Y_EPSILON_PX)
        {
            out_offsets[idx] = alignment.offset_in_container(container, *max_end);
        }
    }
}

#[cfg(test)]
#[path = "original_presentation/tests.rs"]
mod tests;
