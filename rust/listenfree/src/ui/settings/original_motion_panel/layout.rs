//! Device-independent QML geometry, color tokens, easing curves, and
//! zero-allocation animators for ListenFree's original General / Display settings
//! cards (`animationSettings` and `refreshSettings`).
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 12, 62-63, 196-199,
//!   543, 584-715)
//! - `music_player_desktop/components/SegmentedTabBar.qml` (lines 8-93)
//! - `music_player_desktop/components/SettingsSwitch.qml` (lines 6-52)
//! - `music_player_desktop/components/AppTheme.qml` (lines 62, 76, 80-88,
//!   99, 106-107)
//!
//! Kept free of `gpui`, `meliora_*`, `cntp_i18n`, and external crate imports so
//! it compiles and runs standalone under `rustc --edition=2024 --test -D warnings`.

// ---------------------------------------------------------------------------
// Exact QML layout constants
// ---------------------------------------------------------------------------

/// `SettingsPage.qml:543` (`body.spacing: 13`) and `AppTheme.qml:76`.
pub const SECTION_BODY_SPACING: f32 = 13.0;
pub const FONT_FAMILY_WINDOWS: &str = "Microsoft YaHei UI";

/// Section heading (`SettingsPage.qml:584-591`).
pub const SECTION_TITLE_FONT_SIZE: f32 = 10.0;

/// Card chrome (`SettingsPage.qml:601-604, 678-682`).
pub const CARD_RADIUS: f32 = 14.0;
pub const CARD_BORDER_WIDTH: f32 = 1.0;
pub const CARD_PAD_X: f32 = 16.0;

/// `animationSettings` height formula (`SettingsPage.qml:601`):
/// `(animationMatches ? 86 : 0) + (styleMatches && (enabled || filter) ? 50 : 0)`.
pub const ANIMATION_ROW_HEIGHT: f32 = 86.0;
pub const STYLE_ROW_HEIGHT: f32 = 50.0;
pub const ANIMATION_CARD_FULL_HEIGHT: f32 = ANIMATION_ROW_HEIGHT + STYLE_ROW_HEIGHT;
pub const ANIMATION_CARD_HEIGHT_ANIM_MS: f32 = 180.0;

/// `animationSettings` inner anchors (`SettingsPage.qml:613-654`).
pub const ANIM_TITLE_LEFT: f32 = 16.0;
pub const ANIM_TITLE_TOP: f32 = 15.0;
pub const ANIM_TITLE_FONT_SIZE: f32 = 14.0;
pub const ANIM_DETAIL_LEFT: f32 = 16.0;
pub const ANIM_DETAIL_TOP: f32 = 39.0;
pub const ANIM_DETAIL_TO_SWITCH_GAP: f32 = 18.0;
pub const ANIM_DETAIL_FONT_SIZE: f32 = 11.0;
pub const ANIM_SWITCH_RIGHT: f32 = 16.0;
pub const ANIM_SWITCH_TOP: f32 = 15.0;
pub const STYLE_TAB_LEFT: f32 = 16.0;
pub const STYLE_TAB_BOTTOM: f32 = 12.0;

/// `SettingsSwitch.qml:11-51`.
pub const SWITCH_WIDTH: f32 = 48.0;
pub const SWITCH_HEIGHT: f32 = 26.0;
pub const SWITCH_RADIUS: f32 = 13.0;
pub const SWITCH_THUMB_SIZE: f32 = 22.0;
pub const SWITCH_THUMB_RADIUS: f32 = 11.0;
pub const SWITCH_THUMB_INSET: f32 = 2.0;
pub const SWITCH_THUMB_OFF_X: f32 = SWITCH_THUMB_INSET;
pub const SWITCH_THUMB_ON_X: f32 = SWITCH_WIDTH - SWITCH_THUMB_SIZE - SWITCH_THUMB_INSET;
pub const SWITCH_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub const SWITCH_THUMB_BORDER_WIDTH: f32 = 1.0;
pub const SWITCH_COLOR_ANIM_MS: f32 = 100.0;
pub const SWITCH_THUMB_ANIM_MS: f32 = 150.0;
pub const SWITCH_IDLE_OPACITY: f32 = 0.96;
pub const SWITCH_HOVER_OPACITY: f32 = 1.0;
pub const SWITCH_DISABLED_OPACITY: f32 = 0.48;

/// `SegmentedTabBar` configuration in `SettingsPage.qml:659-662` &
/// `SegmentedTabBar.qml:23-81`.
pub const TAB_CELL_WIDTH: f32 = 88.0;
pub const TAB_CELL_MIN_WIDTH: f32 = 56.0;
pub const TAB_CELL_HEIGHT: f32 = 30.0;
pub const TAB_CELL_RADIUS: f32 = 15.0;
pub const TAB_OUTER_PADDING: f32 = 1.0;
pub const TAB_BORDER_WIDTH: f32 = 1.0;
pub const TAB_COUNT: usize = 2;
pub const TAB_TOTAL_WIDTH: f32 = TAB_CELL_WIDTH * (TAB_COUNT as f32) + TAB_OUTER_PADDING * 2.0;
pub const TAB_TOTAL_HEIGHT: f32 = TAB_CELL_HEIGHT + TAB_OUTER_PADDING * 2.0;
pub const TAB_OUTER_RADIUS: f32 = TAB_TOTAL_HEIGHT * 0.5;
pub const TAB_LABEL_PAD_X: f32 = 6.0; // width: parent.width - 12
pub const TAB_FONT_SIZE: f32 = 13.0;
pub const TAB_COLOR_ANIM_MS: f32 = 150.0;
pub const TAB_SLIDE_ANIM_MS: f32 = 220.0;
/// `SegmentedTabBar.qml:45`: `[0.77, 0, 0.175, 1, 1, 1]`.
pub const TAB_SLIDE_BEZIER: [f32; 4] = [0.77, 0.0, 0.175, 1.0];

/// `SettingsRow.qml:304` disabled opacity for unavailable capability controls.
pub const UNAVAILABLE_CONTROL_OPACITY: f32 = 0.5;

/// `refreshSettings` card (`SettingsPage.qml:672-715`).
pub const REFRESH_CARD_HEIGHT: f32 = 108.0;
pub const REFRESH_CARD_MARGIN: f32 = 16.0;
pub const REFRESH_COLUMN_SPACING: f32 = 7.0;
pub const REFRESH_BUTTON_SPACING: f32 = 9.0;
pub const REFRESH_TITLE_FONT_SIZE: f32 = 14.0;
pub const REFRESH_DETAIL_FONT_SIZE: f32 = 11.0;
pub const REFRESH_BUTTON_WIDTH: f32 = 88.0;
pub const REFRESH_BUTTON_MIN_WIDTH: f32 = 56.0;
pub const REFRESH_BUTTON_HEIGHT: f32 = 30.0;
pub const REFRESH_BUTTON_RADIUS: f32 = 15.0;
pub const REFRESH_BUTTON_BORDER_WIDTH: f32 = 1.0;
pub const REFRESH_BUTTON_FONT_SIZE: f32 = 12.0;
pub const REFRESH_BUTTON_COUNT: usize = 4;

/// `AppTheme.qml:82`: `motionScale: motionStyle === "Bright" ? 0.72 : 1.0`.
pub const ELEGANT_MOTION_SCALE: f32 = 1.0;
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;

// ---------------------------------------------------------------------------
// Palette tokens (Qt `#AARRGGBB` converted explicitly to GPUI `0xRRGGBBAA`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionPanelPalette {
    pub is_dark: bool,
    /// `AppTheme.canvasSecondary` (`AppTheme.qml:62`).
    pub section_text_rgb: u32,
    /// `page.panelColor` (`SettingsPage.qml:196`).
    pub panel_rgba: u32,
    /// `SettingsPage.qml:605, 682` (`#46515b` / `#e1e1e3`).
    pub card_border_rgb: u32,
    /// `page.primaryText` (`SettingsPage.qml:197`: `#f2f5f7` / `#25272a`).
    pub primary_text_rgb: u32,
    /// `page.secondaryText` (`SettingsPage.qml:198`: `#d0d8e2` / `#465463`).
    pub secondary_text_rgb: u32,
    /// `AppTheme.textPrimary` (`AppTheme.qml:99`: `#f3f6f8` / `#20262b`),
    /// default `SegmentedTabBar.accentColor` (`SegmentedTabBar.qml:14`).
    pub tab_accent_text_rgb: u32,
    /// `AppTheme.accent` (`AppTheme.qml:88`: `#b5bdc5` / `#58636d`).
    pub accent_rgb: u32,
    /// `SettingsSwitch.qml:26-28`.
    pub switch_on_rgba: u32,
    pub switch_off_rgba: u32,
    pub switch_disabled_rgba: u32,
    pub switch_thumb_rgb: u32,
    pub switch_thumb_border_rgba: u32,
    /// `SegmentedTabBar.qml:27, 29`.
    pub tab_container_bg_rgba: u32,
    pub tab_container_border_rgba: u32,
    /// `AppTheme.tabSelected` (`AppTheme.qml:106`: `#d4434f59` / `#d9f7f8fa`).
    pub tab_selected_bg_rgba: u32,
    /// `SettingsPage.qml:664` (`#22ffffff` / `#0a000000`).
    pub tab_hover_bg_rgba: u32,
    /// `AppTheme.selected` (`AppTheme.qml:107`: `#30ffffff` / `#22000000`).
    pub refresh_selected_bg_rgba: u32,
    /// `SettingsPage.qml:699`.
    pub refresh_hover_bg_rgba: u32,
    pub refresh_idle_bg_rgba: u32,
    /// `SettingsPage.qml:701`.
    pub refresh_border_rgb: u32,
}

impl MotionPanelPalette {
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                is_dark: true,
                section_text_rgb: 0xD4_DC_E5,         // #d4dce5
                panel_rgba: 0x24_2C_35_98,               // Qt #98242c35
                card_border_rgb: 0x46_51_5B,          // #46515b
                primary_text_rgb: 0xF2_F5_F7,         // #f2f5f7
                secondary_text_rgb: 0xD0_D8_E2,       // #d0d8e2
                tab_accent_text_rgb: 0xF3_F6_F8,      // #f3f6f8
                accent_rgb: 0xB5_BD_C5,               // #b5bdc5
                switch_on_rgba: 0x34_C7_59_FF,        // #34c759
                switch_off_rgba: 0x59_63_6C_FF,       // #59636c
                switch_disabled_rgba: 0x45_50_5A_FF,  // #45505a
                switch_thumb_rgb: 0xFF_FF_FF,         // white
                switch_thumb_border_rgba: 0x00_00_00_16, // Qt #16000000
                tab_container_bg_rgba: 0x30_3A_43_66, // Qt #66303a43
                tab_container_border_rgba: 0xFF_FF_FF_38, // Qt #38ffffff
                tab_selected_bg_rgba: 0x43_4F_59_D4,  // Qt #d4434f59
                tab_hover_bg_rgba: 0xFF_FF_FF_22,     // Qt #22ffffff
                refresh_selected_bg_rgba: 0xFF_FF_FF_30, // Qt #30ffffff
                refresh_hover_bg_rgba: 0x45_51_5B_FF, // #45515b
                refresh_idle_bg_rgba: 0x36_42_4C_FF,  // #36424c
                refresh_border_rgb: 0x55_61_6B,       // #55616b
            }
        } else {
            Self {
                is_dark: false,
                section_text_rgb: 0x4E_58_64,         // #4e5864
                panel_rgba: 0xFF_FF_FF_AD,               // Qt #adffffff
                card_border_rgb: 0xE1_E1_E3,          // #e1e1e3
                primary_text_rgb: 0x25_27_2A,         // #25272a
                secondary_text_rgb: 0x46_54_63,       // #465463
                tab_accent_text_rgb: 0x20_26_2B,      // #20262b
                accent_rgb: 0x58_63_6D,               // #58636d
                switch_on_rgba: 0x34_C7_59_FF,        // #34c759
                switch_off_rgba: 0xC7_C9_CC_FF,       // #c7c9cc
                switch_disabled_rgba: 0xD8_DA_DD_FF,  // #d8dadd
                switch_thumb_rgb: 0xFF_FF_FF,         // white
                switch_thumb_border_rgba: 0x00_00_00_16, // Qt #16000000
                tab_container_bg_rgba: 0xFF_FF_FF_38, // Qt #38ffffff
                tab_container_border_rgba: 0x00_00_00_2C, // Qt #2c000000
                tab_selected_bg_rgba: 0xF7_F8_FA_D9,  // Qt #d9f7f8fa
                tab_hover_bg_rgba: 0x00_00_00_0A,     // Qt #0a000000
                refresh_selected_bg_rgba: 0x00_00_00_22, // Qt #22000000
                refresh_hover_bg_rgba: 0xFF_FF_FF_FF, // #ffffff
                refresh_idle_bg_rgba: 0xED_F1_F3_FF,  // #edf1f3
                refresh_border_rgb: 0xD5_DD_E2,       // #d5dde2
            }
        }
    }

    pub const fn switch_track_rgba(self, enabled: bool, checked: bool) -> u32 {
        if !enabled {
            self.switch_disabled_rgba
        } else if checked {
            self.switch_on_rgba
        } else {
            self.switch_off_rgba
        }
    }

    pub const fn refresh_button_bg_rgba(self, selected: bool, hovered: bool, enabled: bool) -> u32 {
        if selected {
            self.refresh_selected_bg_rgba
        } else if enabled && hovered {
            self.refresh_hover_bg_rgba
        } else {
            self.refresh_idle_bg_rgba
        }
    }

    pub const fn refresh_button_border_rgb(self, selected: bool) -> u32 {
        if selected {
            self.accent_rgb
        } else {
            self.refresh_border_rgb
        }
    }
}

// ---------------------------------------------------------------------------
// Responsive layout metrics
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPanelLayout {
    pub container_width: f32,
    pub inner_width: f32,
    pub animation_detail_max_width: f32,
    pub tab_cell_width: f32,
    pub tab_total_width: f32,
    pub tab_total_height: f32,
    pub refresh_button_width: f32,
    pub refresh_row_width: f32,
    pub refresh_gap: f32,
    pub refresh_columns: usize,
    pub refresh_allow_wrap: bool,
}

/// Computes exact QML metrics at normal widths and shrinks controls safely
/// only when the container is too narrow to hold the full 88px pills.
pub fn compute_panel_layout(container_width: f32) -> MotionPanelLayout {
    let cw = if container_width.is_finite() {
        container_width.max(0.0)
    } else {
        0.0
    };
    let inner_width = (cw - CARD_PAD_X * 2.0).max(0.0);

    let animation_detail_max_width =
        (cw - ANIM_DETAIL_LEFT - ANIM_SWITCH_RIGHT - SWITCH_WIDTH - ANIM_DETAIL_TO_SWITCH_GAP)
            .max(0.0);

    let tab_cell_width = if inner_width >= TAB_TOTAL_WIDTH {
        TAB_CELL_WIDTH
    } else {
        ((inner_width - TAB_OUTER_PADDING * 2.0) / (TAB_COUNT as f32))
            .clamp(0.0, TAB_CELL_WIDTH)
    };
    let tab_total_width = tab_cell_width * (TAB_COUNT as f32) + TAB_OUTER_PADDING * 2.0;

    // Preserve original pill size and order on wide windows. At small
    // widths use two rows rather than clipping the new fourth option.
    let refresh_columns = if inner_width >=
        REFRESH_BUTTON_MIN_WIDTH * REFRESH_BUTTON_COUNT as f32
            + REFRESH_BUTTON_SPACING * (REFRESH_BUTTON_COUNT - 1) as f32
    { REFRESH_BUTTON_COUNT } else { 2 };
    let refresh_gap = REFRESH_BUTTON_SPACING.min(inner_width / (refresh_columns - 1) as f32);
    let refresh_button_width = ((inner_width - refresh_gap * (refresh_columns - 1) as f32)
        / refresh_columns as f32).clamp(0.0,REFRESH_BUTTON_WIDTH);
    let refresh_row_width = refresh_button_width * refresh_columns as f32
        + refresh_gap * (refresh_columns - 1) as f32;
    // Keep exact 108px card height whenever the single-line subtitle comfortably fits.
    let refresh_allow_wrap = cw < 420.0 || refresh_columns < REFRESH_BUTTON_COUNT;

    MotionPanelLayout {
        container_width: cw,
        inner_width,
        animation_detail_max_width,
        tab_cell_width,
        tab_total_width,
        tab_total_height: TAB_TOTAL_HEIGHT,
        refresh_button_width,
        refresh_row_width,
        refresh_gap,
        refresh_columns,
        refresh_allow_wrap,
    }
}

/// `SettingsSwitch.qml:37`.
#[inline]
pub fn switch_thumb_x(progress: f32) -> f32 {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    SWITCH_THUMB_OFF_X + (SWITCH_THUMB_ON_X - SWITCH_THUMB_OFF_X) * p
}

/// `SegmentedTabBar.qml:32, 40`.
#[inline]
pub fn tab_indicator_x(progress: f32, cell_width: f32, outer_padding: f32) -> f32 {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cw = if cell_width.is_finite() {
        cell_width.max(0.0)
    } else {
        0.0
    };
    let pad = if outer_padding.is_finite() {
        outer_padding.max(0.0)
    } else {
        0.0
    };
    pad + p * cw
}

// ---------------------------------------------------------------------------
// AppTheme.duration + easing curves
// ---------------------------------------------------------------------------

/// Exact `AppTheme.qml:84-86`:
/// `motionEnabled ? Math.max(0, Math.round(Number(baseMs) * motionScale)) : 0`.
/// System `reduced_motion` also forces `0ms`.
#[inline]
pub fn effective_duration_ms(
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
        ELEGANT_MOTION_SCALE
    };
    // JS Math.round rounds halves toward +infinity.
    (base_ms * scale + 0.5).floor().max(0.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasingKind {
    Linear,
    OutCubic,
    TabSlideBezier,
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() || t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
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

/// Exact `SegmentedTabBar.qml:45` curve `[0.77, 0.0, 0.175, 1.0]`.
#[inline]
pub fn tab_slide_ease(t: f32) -> f32 {
    cubic_bezier_ease(
        t,
        TAB_SLIDE_BEZIER[0],
        TAB_SLIDE_BEZIER[1],
        TAB_SLIDE_BEZIER[2],
        TAB_SLIDE_BEZIER[3],
    )
}

#[inline]
pub fn apply_easing(kind: EasingKind, t: f32) -> f32 {
    match kind {
        EasingKind::Linear => {
            if !t.is_finite() {
                1.0
            } else {
                t.clamp(0.0, 1.0)
            }
        }
        EasingKind::OutCubic => ease_out_cubic(t),
        EasingKind::TabSlideBezier => tab_slide_ease(t),
    }
}

// ---------------------------------------------------------------------------
// Zero-allocation scalar and RGBA color animators
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarAnimator {
    current: f32,
    from: f32,
    target: f32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
    easing: EasingKind,
}

impl ScalarAnimator {
    pub const fn new(initial: f32, easing: EasingKind) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            started_at_ms: None,
            duration_ms: 0.0,
            easing,
        }
    }

    #[inline]
    pub const fn current(&self) -> f32 {
        self.current
    }

    #[inline]
    pub const fn target(&self) -> f32 {
        self.target
    }

    #[inline]
    pub const fn duration_ms(&self) -> f32 {
        self.duration_ms
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.started_at_ms.is_some()
    }

    pub fn snap(&mut self, value: f32) {
        let v = if value.is_finite() { value } else { self.current };
        self.current = v;
        self.from = v;
        self.target = v;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    /// Retargets from the current interpolated position so mid-flight changes
    /// and reversals remain continuous without jumping.
    pub fn set_target(&mut self, target: f32, now_ms: f64, duration_ms: f32) -> bool {
        if !target.is_finite() {
            return self.is_animating();
        }
        let _ = self.advance(now_ms);
        if (target - self.target).abs() < 1.0e-4 && self.started_at_ms.is_some() {
            return true;
        }
        if (target - self.current).abs() < 1.0e-4 {
            self.target = target;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return false;
        }
        if !duration_ms.is_finite() || duration_ms <= 0.0 || !now_ms.is_finite() {
            self.snap(target);
            return false;
        }
        self.from = self.current;
        self.target = target;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = duration_ms;
        true
    }

    /// Updates remaining duration if `duration_ms` changed mid-flight (e.g.
    /// Elegant ↔ Bright switch) without jumping position.
    pub fn retarget_with_duration(&mut self, target: f32, now_ms: f64, duration_ms: f32) -> bool {
        if !target.is_finite() {
            return self.is_animating();
        }
        let _ = self.advance(now_ms);
        if (target - self.current).abs() < 1.0e-4 {
            self.snap(target);
            return false;
        }
        if !duration_ms.is_finite() || duration_ms <= 0.0 || !now_ms.is_finite() {
            self.snap(target);
            return false;
        }
        let target_changed = (target - self.target).abs() >= 1.0e-4;
        let duration_changed = (duration_ms - self.duration_ms).abs() >= 1.0e-4;
        if self.started_at_ms.is_some() && !target_changed && !duration_changed {
            return true;
        }
        self.from = self.current;
        self.target = target;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = duration_ms;
        true
    }

    pub fn advance(&mut self, now_ms: f64) -> (f32, bool) {
        let Some(start) = self.started_at_ms else {
            return (self.current, false);
        };
        if !now_ms.is_finite() || !self.duration_ms.is_finite() || self.duration_ms <= 0.0 {
            self.current = self.target;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return (self.current, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.current = self.target;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return (self.current, false);
        }
        let progress = apply_easing(self.easing, elapsed / self.duration_ms);
        self.current = self.from + (self.target - self.from) * progress;
        (self.current, true)
    }
}

/// Linear RGBA interpolation (`0xRR_GG_BB_AA`), avoiding dirty gray fringes
/// when interpolating from/to fully transparent colors.
pub fn lerp_rgba(from: u32, to: u32, t: f32) -> u32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let lerp_byte = |a: u32, b: u32, shift: u32| -> u32 {
        let av = ((a >> shift) & 0xFF) as f32;
        let bv = ((b >> shift) & 0xFF) as f32;
        (av + (bv - av) * t).round().clamp(0.0, 255.0) as u32
    };
    let mut from_rgb = from;
    let mut to_rgb = to;
    if (from & 0xFF) == 0 && (to & 0xFF) > 0 {
        from_rgb = to & 0xFF_FF_FF_00;
    } else if (to & 0xFF) == 0 && (from & 0xFF) > 0 {
        to_rgb = from & 0xFF_FF_FF_00;
    }
    (lerp_byte(from_rgb, to_rgb, 24) << 24)
        | (lerp_byte(from_rgb, to_rgb, 16) << 16)
        | (lerp_byte(from_rgb, to_rgb, 8) << 8)
        | lerp_byte(from, to, 0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorAnimator {
    current_rgba: u32,
    from_rgba: u32,
    target_rgba: u32,
    started_at_ms: Option<f64>,
    duration_ms: f32,
}

impl ColorAnimator {
    pub const fn new(initial_rgba: u32) -> Self {
        Self {
            current_rgba: initial_rgba,
            from_rgba: initial_rgba,
            target_rgba: initial_rgba,
            started_at_ms: None,
            duration_ms: 0.0,
        }
    }

    #[inline]
    pub const fn current(&self) -> u32 {
        self.current_rgba
    }

    #[inline]
    pub const fn is_animating(&self) -> bool {
        self.started_at_ms.is_some()
    }

    pub fn snap(&mut self, rgba: u32) {
        self.current_rgba = rgba;
        self.from_rgba = rgba;
        self.target_rgba = rgba;
        self.started_at_ms = None;
        self.duration_ms = 0.0;
    }

    pub fn set_target(&mut self, target_rgba: u32, now_ms: f64, duration_ms: f32) -> bool {
        let _ = self.advance(now_ms);
        if target_rgba == self.target_rgba && self.started_at_ms.is_some() {
            return true;
        }
        if target_rgba == self.current_rgba {
            self.target_rgba = target_rgba;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return false;
        }
        if !duration_ms.is_finite() || duration_ms <= 0.0 || !now_ms.is_finite() {
            self.snap(target_rgba);
            return false;
        }
        self.from_rgba = self.current_rgba;
        self.target_rgba = target_rgba;
        self.started_at_ms = Some(now_ms);
        self.duration_ms = duration_ms;
        true
    }

    pub fn advance(&mut self, now_ms: f64) -> (u32, bool) {
        let Some(start) = self.started_at_ms else {
            return (self.current_rgba, false);
        };
        if !now_ms.is_finite() || !self.duration_ms.is_finite() || self.duration_ms <= 0.0 {
            self.current_rgba = self.target_rgba;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return (self.current_rgba, false);
        }
        let elapsed = (now_ms - start).max(0.0) as f32;
        if elapsed >= self.duration_ms {
            self.current_rgba = self.target_rgba;
            self.started_at_ms = None;
            self.duration_ms = 0.0;
            return (self.current_rgba, false);
        }
        self.current_rgba = lerp_rgba(self.from_rgba, self.target_rgba, elapsed / self.duration_ms);
        (self.current_rgba, true)
    }
}
