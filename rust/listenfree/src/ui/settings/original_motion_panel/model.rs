//! Pure controlled state, search filtering, capability flags, and animation
//! coordination for ListenFree's original General / Display settings cards
//! (`animationSettings` and `refreshSettings`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 12, 27-31, 62-63,
//!   72-75, 96, 112-113, 584-715)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 8-93)
//! - `music_player_desktop/components/SettingsSwitch.qml` (lines 6-52)
//! - `music_player_desktop/components/AppTheme.qml` (lines 80-86)
//! - `music_player_desktop/translations/en_US.json` (lines 60, 78, 151, 210,
//!   291, 294-297, 380, 509)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

use super::layout::{
    ANIMATION_CARD_HEIGHT_ANIM_MS, ANIMATION_ROW_HEIGHT, ColorAnimator, EasingKind,
    MotionPanelPalette, STYLE_ROW_HEIGHT, SWITCH_COLOR_ANIM_MS, SWITCH_THUMB_ANIM_MS,
    ScalarAnimator, TAB_COLOR_ANIM_MS, TAB_SLIDE_ANIM_MS, effective_duration_ms,
};

// ---------------------------------------------------------------------------
// Stable setting keys & original bilingual copy
// ---------------------------------------------------------------------------

pub const GENERAL_CATEGORY_INDEX: u8 = 0;

/// `SettingsPage.qml:96, 112-113`.
pub const KEY_MOTION_ENABLED: &str = "ui.motionEnabled";
pub const KEY_MOTION_STYLE: &str = "ui.motionStyle";
pub const KEY_REFRESH_RATE_LIMIT: &str = "ui.refreshRateLimit";

/// Original copy from `SettingsPage.qml` & `translations/en_US.json`.
pub const TEXT_CATEGORY_GENERAL_ZH: &str = "基本";
pub const TEXT_CATEGORY_GENERAL_EN: &str = "General";

pub const TEXT_SECTION_DISPLAY_ZH: &str = "显示设置";
pub const TEXT_SECTION_DISPLAY_EN: &str = "Display settings";

pub const TEXT_ANIMATION_TITLE_ZH: &str = "应用动画";
pub const TEXT_ANIMATION_TITLE_EN: &str = "Interface animations";

pub const TEXT_ANIMATION_DETAIL_ZH: &str = "关闭后组件立即切换；开启后可选择动效节奏。";
pub const TEXT_ANIMATION_DETAIL_EN: &str =
    "Turn off for instant transitions; turn on to choose a motion style.";

pub const TEXT_STYLE_ELEGANT_ZH: &str = "优雅";
pub const TEXT_STYLE_ELEGANT_EN: &str = "Elegant";

pub const TEXT_STYLE_BRIGHT_ZH: &str = "明快";
pub const TEXT_STYLE_BRIGHT_EN: &str = "Bright";

pub const TEXT_REFRESH_TITLE_ZH: &str = "界面刷新率上限";
pub const TEXT_REFRESH_TITLE_EN: &str = "Frame rate limit";

pub const TEXT_REFRESH_DETAIL_ZH: &str = "限制界面动画和歌词滚动的最高刷新率，不修改显示器设置。";
pub const TEXT_REFRESH_DETAIL_EN: &str =
    "Limit interface animation and lyric scrolling frame rates without changing display settings.";

/// Exact search haystacks from `SettingsPage.qml:596-597, 675` and `en_US.json:295-297`.
pub const SEARCH_ANIMATION_ZH: &str = "显示设置 应用动画 关闭后组件立即切换 开启动效";
pub const SEARCH_ANIMATION_EN: &str =
    "Display settings Interface animations Instant transitions Enable motion";

pub const SEARCH_STYLE_ZH: &str = "显示设置 动效节奏 动画风格 优雅 明快";
pub const SEARCH_STYLE_EN: &str = "Display settings Motion rhythm Animation style Elegant Bright";

pub const SEARCH_REFRESH_ZH: &str =
    "显示设置 界面刷新率上限 限制界面动画和歌词滚动的最高刷新率 不修改显示器设置 60 90 120 Hz";
pub const SEARCH_REFRESH_EN: &str =
    "Display settings Frame rate limit Interface animations Lyric scrolling Display unchanged 60 90 120 Hz";

/// Honest default unavailable reasons when host capability flags are false.
pub const DEFAULT_UNAVAILABLE_MOTION_ENABLED_ZH: &str = "应用动画开关待接入";
pub const DEFAULT_UNAVAILABLE_MOTION_ENABLED_EN: &str = "Interface animation setting not yet wired";

pub const DEFAULT_UNAVAILABLE_MOTION_STYLE_ZH: &str = "动效节奏调度待接入";
pub const DEFAULT_UNAVAILABLE_MOTION_STYLE_EN: &str = "Motion style timing backend not yet wired";

pub const DEFAULT_UNAVAILABLE_REFRESH_RATE_ZH: &str = "界面帧率限制调度待接入";
pub const DEFAULT_UNAVAILABLE_REFRESH_RATE_EN: &str = "Frame rate limiter backend not yet wired";

// ---------------------------------------------------------------------------
// Domain enums (strict original value domains)
// ---------------------------------------------------------------------------

/// Exact `ui.motionStyle` values (`SettingsPage.qml:63, 657-658`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MotionStyle {
    #[default]
    Elegant,
    Bright,
}

impl MotionStyle {
    pub const ALL: [Self; 2] = [Self::Elegant, Self::Bright];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::Elegant => 0,
            Self::Bright => 1,
        }
    }

    #[inline]
    pub const fn normalized_position(self) -> f32 {
        match self {
            Self::Elegant => 0.0,
            Self::Bright => 1.0,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Elegant => "Elegant",
            Self::Bright => "Bright",
        }
    }

    #[inline]
    pub const fn is_bright(self) -> bool {
        matches!(self, Self::Bright)
    }

    #[inline]
    pub const fn label(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Elegant, true) => TEXT_STYLE_ELEGANT_ZH,
            (Self::Elegant, false) => TEXT_STYLE_ELEGANT_EN,
            (Self::Bright, true) => TEXT_STYLE_BRIGHT_ZH,
            (Self::Bright, false) => TEXT_STYLE_BRIGHT_EN,
        }
    }

    /// Parses exact original values only.
    pub fn try_from_str(value: &str) -> Option<Self> {
        match value.trim() {
            "Elegant" => Some(Self::Elegant),
            "Bright" => Some(Self::Bright),
            _ => None,
        }
    }

    /// Falls back to original default (`Elegant`) for unknown persisted values.
    pub fn from_str_or_default(value: &str) -> Self {
        Self::try_from_str(value).unwrap_or_default()
    }
}

/// Exact `ui.refreshRateLimit` values (`SettingsPage.qml:12, 692`).
/// Intentionally contains ONLY `60 / 90 / 120 Hz` (no 144/165 added).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RefreshRateLimit {
    #[default]
    Hz60,
    Hz90,
    Hz120,
}

impl RefreshRateLimit {
    pub const ALL: [Self; 3] = [Self::Hz60, Self::Hz90, Self::Hz120];

    #[inline]
    pub const fn as_hz(self) -> u32 {
        match self {
            Self::Hz60 => 60,
            Self::Hz90 => 90,
            Self::Hz120 => 120,
        }
    }

    #[inline]
    pub const fn as_setting_str(self) -> &'static str {
        match self {
            Self::Hz60 => "60",
            Self::Hz90 => "90",
            Self::Hz120 => "120",
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hz60 => "60 Hz",
            Self::Hz90 => "90 Hz",
            Self::Hz120 => "120 Hz",
        }
    }

    /// Strictly accepts only `60`, `90`, or `120`.
    pub const fn try_from_hz(hz: u32) -> Option<Self> {
        match hz {
            60 => Some(Self::Hz60),
            90 => Some(Self::Hz90),
            120 => Some(Self::Hz120),
            _ => None,
        }
    }

    /// Clamps any out-of-range value back to the original default (`60 Hz`).
    pub const fn from_hz_or_default(hz: u32) -> Self {
        match Self::try_from_hz(hz) {
            Some(rate) => rate,
            None => Self::Hz60,
        }
    }

    pub fn try_from_setting_str(value: &str) -> Option<Self> {
        let hz = value.trim().parse::<u32>().ok()?;
        Self::try_from_hz(hz)
    }

    pub fn from_setting_str_or_default(value: &str) -> Self {
        Self::try_from_setting_str(value).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Capabilities, snapshots, and host intents
// ---------------------------------------------------------------------------

/// Capability flags injected by the host so unwired backend settings stay
/// visible in place, explicitly disabled, and never fake success.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionPanelCapabilities {
    /// Existing `ui.motionEnabled` backend switch (default `true`).
    pub motion_enabled_available: bool,
    /// `ui.motionStyle` global duration scaling backend (default `false`).
    pub motion_style_available: bool,
    /// `ui.refreshRateLimit` animation/lyric frame cap scheduler (default `false`).
    pub refresh_rate_available: bool,
    pub motion_enabled_unavailable_reason: Option<String>,
    pub motion_style_unavailable_reason: Option<String>,
    pub refresh_rate_unavailable_reason: Option<String>,
}

impl Default for MotionPanelCapabilities {
    fn default() -> Self {
        Self {
            motion_enabled_available: true,
            motion_style_available: false,
            refresh_rate_available: false,
            motion_enabled_unavailable_reason: None,
            motion_style_unavailable_reason: None,
            refresh_rate_unavailable_reason: None,
        }
    }
}

impl MotionPanelCapabilities {
    pub const fn all_available() -> Self {
        Self {
            motion_enabled_available: true,
            motion_style_available: true,
            refresh_rate_available: true,
            motion_enabled_unavailable_reason: None,
            motion_style_unavailable_reason: None,
            refresh_rate_unavailable_reason: None,
        }
    }

    pub fn motion_enabled_reason(&self, chinese: bool) -> Option<&str> {
        if self.motion_enabled_available {
            return None;
        }
        Some(
            self.motion_enabled_unavailable_reason
                .as_deref()
                .unwrap_or(if chinese {
                    DEFAULT_UNAVAILABLE_MOTION_ENABLED_ZH
                } else {
                    DEFAULT_UNAVAILABLE_MOTION_ENABLED_EN
                }),
        )
    }

    pub fn motion_style_reason(&self, chinese: bool) -> Option<&str> {
        if self.motion_style_available {
            return None;
        }
        Some(
            self.motion_style_unavailable_reason
                .as_deref()
                .unwrap_or(if chinese {
                    DEFAULT_UNAVAILABLE_MOTION_STYLE_ZH
                } else {
                    DEFAULT_UNAVAILABLE_MOTION_STYLE_EN
                }),
        )
    }

    pub fn refresh_rate_reason(&self, chinese: bool) -> Option<&str> {
        if self.refresh_rate_available {
            return None;
        }
        Some(
            self.refresh_rate_unavailable_reason
                .as_deref()
                .unwrap_or(if chinese {
                    DEFAULT_UNAVAILABLE_REFRESH_RATE_ZH
                } else {
                    DEFAULT_UNAVAILABLE_REFRESH_RATE_EN
                }),
        )
    }
}

/// Immutable host-confirmed snapshot driving the controlled panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionPanelSnapshot {
    pub selected_category: u8,
    pub filter_text: String,
    pub chinese: bool,
    pub dark_mode: bool,
    /// OS/system reduced-motion flag; disables transitions independently of `motion_enabled`.
    pub reduced_motion: bool,
    /// Host-confirmed `ui.motionEnabled` (`SettingsPage.qml:62`, default `true`).
    pub motion_enabled: bool,
    /// Host-confirmed `ui.motionStyle` (`SettingsPage.qml:63`, default `Elegant`).
    pub motion_style: MotionStyle,
    /// Host-confirmed `ui.refreshRateLimit` (`SettingsPage.qml:12`, default `60 Hz`).
    pub refresh_rate_limit: RefreshRateLimit,
    pub capabilities: MotionPanelCapabilities,
}

impl Default for MotionPanelSnapshot {
    fn default() -> Self {
        Self::original_default()
    }
}

impl MotionPanelSnapshot {
    pub fn original_default() -> Self {
        Self {
            selected_category: GENERAL_CATEGORY_INDEX,
            filter_text: String::new(),
            chinese: true,
            dark_mode: false,
            reduced_motion: false,
            motion_enabled: true,
            motion_style: MotionStyle::Elegant,
            refresh_rate_limit: RefreshRateLimit::Hz60,
            capabilities: MotionPanelCapabilities::default(),
        }
    }

    #[inline]
    pub const fn effective_motion_enabled(&self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }

    /// Computes effective duration using the host-confirmed style and flags.
    #[inline]
    pub fn effective_duration_ms(&self, base_ms: f32) -> f32 {
        effective_duration_ms(
            base_ms,
            self.motion_enabled,
            self.motion_style.is_bright(),
            self.reduced_motion,
        )
    }

    /// `SettingsPage.qml:608`:
    /// `duration: page.animationsEnabled ? AppTheme.duration(180) : 0`.
    #[inline]
    pub fn card_height_duration_ms(&self) -> f32 {
        self.effective_duration_ms(ANIMATION_CARD_HEIGHT_ANIM_MS)
    }

    /// `SegmentedTabBar.qml:43`:
    /// `duration: root.reduceMotion ? 0 : AppTheme.duration(220)`.
    #[inline]
    pub fn tab_slide_duration_ms(&self) -> f32 {
        self.effective_duration_ms(TAB_SLIDE_ANIM_MS)
    }

    /// `SegmentedTabBar.qml:38`.
    #[inline]
    pub fn tab_color_duration_ms(&self) -> f32 {
        self.effective_duration_ms(TAB_COLOR_ANIM_MS)
    }

    /// `SettingsSwitch.qml:31`.
    #[inline]
    pub fn switch_color_duration_ms(&self) -> f32 {
        self.effective_duration_ms(SWITCH_COLOR_ANIM_MS)
    }

    /// `SettingsSwitch.qml:42`.
    #[inline]
    pub fn switch_thumb_duration_ms(&self) -> f32 {
        self.effective_duration_ms(SWITCH_THUMB_ANIM_MS)
    }
}

/// Independent host intents emitted by user interaction.
/// This module never mutates persisted settings directly; the host applies or
/// rejects each intent and feeds back a new [`MotionPanelSnapshot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionPanelIntent {
    SetMotionEnabled(bool),
    SetMotionStyle(MotionStyle),
    SetRefreshLimit(RefreshRateLimit),
}

// ---------------------------------------------------------------------------
// Exact QML search matching & visibility rules
// ---------------------------------------------------------------------------

/// Mirrors `SettingsPage.qml:27-31`:
/// `(categories[0] + " " + text).toLowerCase()` must contain every
/// whitespace-delimited query word.
pub fn matches_general_search(text: &str, filter_text: &str, chinese: bool) -> bool {
    let trimmed = filter_text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let category = if chinese {
        TEXT_CATEGORY_GENERAL_ZH
    } else {
        TEXT_CATEGORY_GENERAL_EN
    };
    let haystack = format!("{category} {text}").to_lowercase();
    trimmed
        .to_lowercase()
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPanelVisibility {
    pub filter_active: bool,
    pub animation_matches: bool,
    pub style_matches: bool,
    pub refresh_matches: bool,
    pub section_visible: bool,
    pub animation_card_visible: bool,
    pub animation_row_visible: bool,
    pub animation_switch_enabled: bool,
    pub style_row_visible: bool,
    pub style_row_enabled: bool,
    pub refresh_card_visible: bool,
    pub refresh_buttons_enabled: bool,
    pub animation_card_target_height: f32,
}

/// Evaluates exact `SettingsPage.qml:584-677` visibility, enablement, and
/// height target (`86` + `50` conditional).
///
/// Intentional whitespace guard: uses `!filter_text.trim().is_empty()` rather
/// than raw `filterText.length > 0` so trailing spaces never leave a disabled
/// style row stuck open, matching `matches()` and `original_settings.rs:704`.
pub fn compute_visibility(snapshot: &MotionPanelSnapshot) -> MotionPanelVisibility {
    let filter_active = !snapshot.filter_text.trim().is_empty();
    let (anim_text, style_text, refresh_text) = if snapshot.chinese {
        (SEARCH_ANIMATION_ZH, SEARCH_STYLE_ZH, SEARCH_REFRESH_ZH)
    } else {
        (SEARCH_ANIMATION_EN, SEARCH_STYLE_EN, SEARCH_REFRESH_EN)
    };

    let animation_matches = matches_general_search(anim_text, &snapshot.filter_text, snapshot.chinese);
    let style_matches = matches_general_search(style_text, &snapshot.filter_text, snapshot.chinese);
    let refresh_matches =
        matches_general_search(refresh_text, &snapshot.filter_text, snapshot.chinese);

    let in_general = snapshot.selected_category == GENERAL_CATEGORY_INDEX;
    let show_style_slot = style_matches && (snapshot.motion_enabled || filter_active);
    let animation_has_matches = animation_matches || style_matches;
    let animation_card_target_height = (if animation_matches {
        ANIMATION_ROW_HEIGHT
    } else {
        0.0
    }) + (if show_style_slot {
        STYLE_ROW_HEIGHT
    } else {
        0.0
    });

    MotionPanelVisibility {
        filter_active,
        animation_matches,
        style_matches,
        refresh_matches,
        section_visible: in_general && (animation_has_matches || refresh_matches),
        animation_card_visible: in_general && animation_has_matches,
        animation_row_visible: in_general && animation_matches,
        animation_switch_enabled: in_general
            && animation_matches
            && snapshot.capabilities.motion_enabled_available,
        style_row_visible: in_general && show_style_slot,
        style_row_enabled: in_general
            && show_style_slot
            && snapshot.motion_enabled
            && snapshot.capabilities.motion_style_available,
        refresh_card_visible: in_general && refresh_matches,
        refresh_buttons_enabled: in_general
            && refresh_matches
            && snapshot.capabilities.refresh_rate_available,
        animation_card_target_height,
    }
}

/// Convenience helper for host category search (`matchingCategories`).
pub fn has_matches_for_filter(filter_text: &str, chinese: bool) -> bool {
    let (anim_text, style_text, refresh_text) = if chinese {
        (SEARCH_ANIMATION_ZH, SEARCH_STYLE_ZH, SEARCH_REFRESH_ZH)
    } else {
        (SEARCH_ANIMATION_EN, SEARCH_STYLE_EN, SEARCH_REFRESH_EN)
    };
    matches_general_search(anim_text, filter_text, chinese)
        || matches_general_search(style_text, filter_text, chinese)
        || matches_general_search(refresh_text, filter_text, chinese)
}

// ---------------------------------------------------------------------------
// Controlled interaction & animation coordinator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionFrame {
    pub card_height: f32,
    pub tab_progress: f32,
    pub tab_selected_bg_rgba: u32,
    pub switch_thumb_progress: f32,
    pub switch_track_rgba: u32,
    pub animating: bool,
}

#[derive(Clone, Debug)]
pub struct MotionPanelState {
    snapshot: MotionPanelSnapshot,
    visibility: MotionPanelVisibility,
    switch_hovered: bool,
    style_hovered: Option<MotionStyle>,
    refresh_hovered: Option<RefreshRateLimit>,
    card_height_anim: ScalarAnimator,
    tab_x_anim: ScalarAnimator,
    tab_color_anim: ColorAnimator,
    switch_thumb_anim: ScalarAnimator,
    switch_color_anim: ColorAnimator,
}

impl MotionPanelState {
    pub fn new(snapshot: MotionPanelSnapshot) -> Self {
        let visibility = compute_visibility(&snapshot);
        let palette = MotionPanelPalette::for_theme(snapshot.dark_mode);
        let initial_switch_track = palette.switch_track_rgba(
            snapshot.capabilities.motion_enabled_available,
            snapshot.motion_enabled,
        );
        let initial_thumb = if snapshot.motion_enabled { 1.0 } else { 0.0 };
        Self {
            card_height_anim: ScalarAnimator::new(
                visibility.animation_card_target_height,
                EasingKind::OutCubic,
            ),
            tab_x_anim: ScalarAnimator::new(
                snapshot.motion_style.normalized_position(),
                EasingKind::TabSlideBezier,
            ),
            tab_color_anim: ColorAnimator::new(palette.tab_selected_bg_rgba),
            switch_thumb_anim: ScalarAnimator::new(initial_thumb, EasingKind::OutCubic),
            switch_color_anim: ColorAnimator::new(initial_switch_track),
            snapshot,
            visibility,
            switch_hovered: false,
            style_hovered: None,
            refresh_hovered: None,
        }
    }

    #[inline]
    pub fn snapshot(&self) -> &MotionPanelSnapshot {
        &self.snapshot
    }

    #[inline]
    pub fn visibility(&self) -> MotionPanelVisibility {
        self.visibility
    }

    #[inline]
    pub fn switch_hovered(&self) -> bool {
        self.switch_hovered
    }

    #[inline]
    pub fn style_hovered(&self) -> Option<MotionStyle> {
        self.style_hovered
    }

    #[inline]
    pub fn refresh_hovered(&self) -> Option<RefreshRateLimit> {
        self.refresh_hovered
    }

    #[inline]
    pub fn is_animating(&self) -> bool {
        self.card_height_anim.is_animating()
            || self.tab_x_anim.is_animating()
            || self.tab_color_anim.is_animating()
            || self.switch_thumb_anim.is_animating()
            || self.switch_color_anim.is_animating()
    }

    pub fn set_switch_hovered(&mut self, hovered: bool) -> bool {
        let next = hovered && self.visibility.animation_switch_enabled;
        if self.switch_hovered == next {
            return false;
        }
        self.switch_hovered = next;
        true
    }

    pub fn set_style_hovered(&mut self, style: Option<MotionStyle>) -> bool {
        let next = style.filter(|_| self.visibility.style_row_enabled);
        if self.style_hovered == next {
            return false;
        }
        self.style_hovered = next;
        true
    }

    pub fn set_refresh_hovered(&mut self, rate: Option<RefreshRateLimit>) -> bool {
        let next = rate.filter(|_| self.visibility.refresh_buttons_enabled);
        if self.refresh_hovered == next {
            return false;
        }
        self.refresh_hovered = next;
        true
    }

    /// Emits `SetMotionEnabled(!current)` if enabled; never mutates `self.snapshot`.
    pub fn request_toggle_motion(&self) -> Option<MotionPanelIntent> {
        if !self.visibility.animation_switch_enabled {
            return None;
        }
        Some(MotionPanelIntent::SetMotionEnabled(!self.snapshot.motion_enabled))
    }

    /// Emits `SetMotionEnabled(enabled)` only when enabled and different from current state.
    pub fn request_set_motion_enabled(&self, enabled: bool) -> Option<MotionPanelIntent> {
        if !self.visibility.animation_switch_enabled || enabled == self.snapshot.motion_enabled {
            return None;
        }
        Some(MotionPanelIntent::SetMotionEnabled(enabled))
    }

    /// Emits `SetMotionStyle(style)` only when style row is enabled and value changes.
    pub fn request_set_motion_style(&self, style: MotionStyle) -> Option<MotionPanelIntent> {
        if !self.visibility.style_row_enabled || style == self.snapshot.motion_style {
            return None;
        }
        Some(MotionPanelIntent::SetMotionStyle(style))
    }

    /// Emits `SetRefreshLimit(rate)` only when refresh buttons are enabled and value changes.
    pub fn request_set_refresh_limit(&self, rate: RefreshRateLimit) -> Option<MotionPanelIntent> {
        if !self.visibility.refresh_buttons_enabled || rate == self.snapshot.refresh_rate_limit {
            return None;
        }
        Some(MotionPanelIntent::SetRefreshLimit(rate))
    }

    /// Strict numeric helper rejecting out-of-range rates such as `144` or `165`.
    pub fn request_set_refresh_hz(&self, hz: u32) -> Option<MotionPanelIntent> {
        let rate = RefreshRateLimit::try_from_hz(hz)?;
        self.request_set_refresh_limit(rate)
    }

    /// Applies a new host-confirmed snapshot and retargets active animations
    /// smoothly (or snaps immediately when animations/reduced motion require it).
    /// Returns `true` if any animator needs animation frames.
    pub fn sync_snapshot(&mut self, next: MotionPanelSnapshot, now_ms: f64) -> bool {
        let prev_vis = self.visibility;
        let prev_cat = self.snapshot.selected_category;
        let prev_style = self.snapshot.motion_style;
        let next_vis = compute_visibility(&next);
        let palette = MotionPanelPalette::for_theme(next.dark_mode);

        let height_dur = next.card_height_duration_ms();
        let tab_slide_dur = next.tab_slide_duration_ms();
        let tab_color_dur = next.tab_color_duration_ms();
        let switch_color_dur = next.switch_color_duration_ms();
        let switch_thumb_dur = next.switch_thumb_duration_ms();

        let target_thumb = if next.motion_enabled { 1.0 } else { 0.0 };
        let target_switch_track = palette.switch_track_rgba(
            next.capabilities.motion_enabled_available,
            next.motion_enabled,
        );
        let target_tab_pos = next.motion_style.normalized_position();
        let target_tab_bg = palette.tab_selected_bg_rgba;

        if !next.effective_motion_enabled() || prev_cat != next.selected_category {
            self.card_height_anim
                .snap(next_vis.animation_card_target_height);
            self.tab_x_anim.snap(target_tab_pos);
            self.tab_color_anim.snap(target_tab_bg);
            self.switch_thumb_anim.snap(target_thumb);
            self.switch_color_anim.snap(target_switch_track);
        } else {
            if !prev_vis.animation_card_visible && next_vis.animation_card_visible {
                self.card_height_anim
                    .snap(next_vis.animation_card_target_height);
            } else {
                let _ = self.card_height_anim.set_target(
                    next_vis.animation_card_target_height,
                    now_ms,
                    height_dur,
                );
            }

            if !prev_vis.style_row_visible && next_vis.style_row_visible {
                self.tab_x_anim.snap(target_tab_pos);
            } else if prev_style != next.motion_style && self.tab_x_anim.is_animating() {
                // Mid-flight style reversal or rhythm switch updates duration
                // from the current interpolated position without jumping.
                let _ = self
                    .tab_x_anim
                    .retarget_with_duration(target_tab_pos, now_ms, tab_slide_dur);
            } else {
                let _ = self
                    .tab_x_anim
                    .set_target(target_tab_pos, now_ms, tab_slide_dur);
            }

            let _ = self
                .tab_color_anim
                .set_target(target_tab_bg, now_ms, tab_color_dur);
            let _ = self
                .switch_thumb_anim
                .set_target(target_thumb, now_ms, switch_thumb_dur);
            let _ = self
                .switch_color_anim
                .set_target(target_switch_track, now_ms, switch_color_dur);
        }

        self.snapshot = next;
        self.visibility = next_vis;

        if !self.visibility.animation_switch_enabled {
            self.switch_hovered = false;
        }
        if !self.visibility.style_row_enabled {
            self.style_hovered = None;
        }
        if !self.visibility.refresh_buttons_enabled {
            self.refresh_hovered = None;
        }

        self.is_animating()
    }

    /// Advances all 5 animators to `now_ms` with zero heap allocation.
    pub fn advance(&mut self, now_ms: f64) -> MotionFrame {
        let (card_height, h_anim) = self.card_height_anim.advance(now_ms);
        let (tab_progress, tx_anim) = self.tab_x_anim.advance(now_ms);
        let (tab_selected_bg_rgba, tc_anim) = self.tab_color_anim.advance(now_ms);
        let (switch_thumb_progress, st_anim) = self.switch_thumb_anim.advance(now_ms);
        let (switch_track_rgba, sc_anim) = self.switch_color_anim.advance(now_ms);
        MotionFrame {
            card_height,
            tab_progress,
            tab_selected_bg_rgba,
            switch_thumb_progress,
            switch_track_rgba,
            animating: h_anim || tx_anim || tc_anim || st_anim || sc_anim,
        }
    }
}
