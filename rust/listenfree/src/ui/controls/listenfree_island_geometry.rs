//! ListenFree `FloatingPlayer.qml` (`09e69cfe`) pure standard-library geometry model.
//!
//! Reference (read-only):
//! `https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop`
//! - `ui/bootstrap/Main.qml:8-11` (`width: 1040`, `height: 709`, `minimumWidth: 1040`, `minimumHeight: 709`)
//! - `components/AppTheme.qml:36-40` (`expandedPlayerCornerRadius: 18`, `playerEdgeMargin: 14`, `normalWindowCornerRadius: 32`)
//! - `AppShell.qml:1322-1333` (`expandedWidth: shell.width - 2 * playerEdgeMargin`, `x: 14`, `y: parent.height - height - 14`)
//! - `components/FloatingPlayer.qml:42-50,83-84,124-497`
//! - `components/RoundIconButton.qml:16,30,49,122`
//! - `components/ProgressBar.qml:19,43-46,63-64`
//!
//! This file intentionally depends only on Rust's standard library so it can be verified
//! standalone with `rustc --edition 2024 --test` without requiring a GPUI workspace build.

/// `ui/bootstrap/Main.qml:10-11`
#[allow(dead_code)]
pub const QML_MIN_WINDOW_WIDTH: f32 = 1040.0;
#[allow(dead_code)]
pub const QML_MIN_WINDOW_HEIGHT: f32 = 709.0;

/// `components/AppTheme.qml:36-39`
pub const EDGE_MARGIN: f32 = 14.0;
pub const CORNER_RADIUS_EXPANDED: f32 = 18.0;
#[allow(dead_code)]
pub const NORMAL_WINDOW_CORNER_RADIUS: f32 = CORNER_RADIUS_EXPANDED + EDGE_MARGIN;

/// `components/FloatingPlayer.qml:42-44,83-84`
#[allow(dead_code)]
pub const DEFAULT_EXPANDED_WIDTH: f32 = 1173.0;
pub const COLLAPSED_WIDTH: f32 = 166.0;
pub const HEIGHT_EXPANDED: f32 = 80.0;
pub const HEIGHT_COLLAPSED: f32 = 62.0;
pub const CORNER_RADIUS_COLLAPSED: f32 = 31.0;

/// `components/FloatingPlayer.qml:48-50,142`
pub const COVER_X_EXPANDED: f32 = 14.0;
pub const COVER_X_COLLAPSED: f32 = 10.0;
pub const COVER_SIZE_EXPANDED: f32 = 52.0;
pub const COVER_SIZE_COLLAPSED: f32 = 46.0;
pub const COVER_RADIUS_EXPANDED: f32 = 11.0;
pub const COVER_RADIUS_COLLAPSED: f32 = COVER_SIZE_COLLAPSED / 2.0;

/// `components/FloatingPlayer.qml:161-188`
pub const TRACK_INFO_X: f32 = 94.0;
pub const TRACK_INFO_Y: f32 = 15.0;
pub const TRACK_INFO_MAX_WIDTH: f32 = 270.0;
pub const TRACK_INFO_CENTER_OFFSET: f32 = 190.0;
/// Fits title (`14px`) + QML `spacing: 4` + subtitle (`11px`) cleanly above `currentTimeLabel` (`y: 60`).
pub const TRACK_INFO_HEIGHT: f32 = 40.0;
#[allow(dead_code)]
pub const TRACK_INFO_SPACING: f32 = 4.0;
#[allow(dead_code)]
pub const TRACK_TITLE_PIXEL_SIZE: f32 = 14.0;
#[allow(dead_code)]
pub const TRACK_SUBTITLE_PIXEL_SIZE: f32 = 11.0;

/// `components/FloatingPlayer.qml:191-238` & `components/RoundIconButton.qml:16`
pub const ROW1_Y: f32 = 10.0;
pub const BUTTON_DIAMETER_EXPANDED: f32 = 34.0;
pub const BUTTON_GLYPH_RATIO: f32 = 0.52;
pub const TRANSPORT_BUTTON_COUNT: f32 = 3.0;
pub const RIGHT_BUTTON_COUNT: f32 = 5.0;
pub const TRANSPORT_SPACING: f32 = 12.0;
pub const RIGHT_SPACING: f32 = 12.0;
pub const RIGHT_MARGIN: f32 = 18.0;

/// Below this island width (`598px`), centered `3×34 + 2×12` transport touches right `5×34 + 4×12 + 18`.
/// Corresponding viewport width is `598 + 2×14 = 626px`.
pub const QML_SYMMETRIC_MIN_ISLAND_WIDTH: f32 = 598.0;
pub const QML_SYMMETRIC_MIN_VIEWPORT_WIDTH: f32 =
    QML_SYMMETRIC_MIN_ISLAND_WIDTH + 2.0 * EDGE_MARGIN;

/// `components/FloatingPlayer.qml:276-377`
pub const VOLUME_CAPSULE_HEIGHT_EXPANDED: f32 = 144.0;
#[allow(dead_code)]
pub const VOLUME_CAPSULE_HEIGHT_COLLAPSED: f32 = 34.0;
pub const VOLUME_VALUE_Y: f32 = 9.0;
pub const VOLUME_VALUE_PIXEL_SIZE: f32 = 11.0;
pub const VOLUME_SLIDER_Y: f32 = 32.0;
pub const VOLUME_SLIDER_WIDTH: f32 = 18.0;
pub const VOLUME_SLIDER_HEIGHT_INSET: f32 = 74.0;

/// `components/FloatingPlayer.qml:393-427`
pub const COLLAPSED_PLAY_X: f32 = 66.0;
pub const COLLAPSED_PLAY_Y: f32 = 10.0;
pub const COLLAPSED_PLAY_DIAMETER: f32 = 42.0;
pub const COLLAPSED_EXPAND_X: f32 = 120.0;
pub const COLLAPSED_EXPAND_Y: f32 = 13.0;
pub const COLLAPSED_EXPAND_DIAMETER: f32 = 36.0;

/// `components/FloatingPlayer.qml:429-497` & `components/ProgressBar.qml:19,43-46`
pub const CURRENT_TIME_X: f32 = 94.0;
pub const CURRENT_TIME_Y: f32 = 60.0;
pub const CURRENT_TIME_WIDTH: f32 = 42.0;
pub const CURRENT_TIME_HEIGHT: f32 = 18.0;
pub const TIME_LABEL_PIXEL_SIZE: f32 = 10.0;
pub const PROGRESS_BAR_Y: f32 = 64.0;
pub const PROGRESS_BAR_HEIGHT: f32 = 14.0;
pub const PROGRESS_BAR_GAP: f32 = 8.0;
pub const PROGRESS_TRACK_THICKNESS: f32 = 4.0;
pub const PROGRESS_TRACK_RADIUS: f32 = 2.0;
pub const REMAINING_TIME_Y: f32 = 60.0;
pub const REMAINING_TIME_WIDTH: f32 = 48.0;
pub const REMAINING_TIME_HEIGHT: f32 = 18.0;
#[allow(dead_code)]
pub const LIVE_WAVE_X: f32 = 94.0;
#[allow(dead_code)]
pub const LIVE_WAVE_Y: f32 = 62.0;
#[allow(dead_code)]
pub const LIVE_WAVE_RIGHT_MARGIN: f32 = 22.0;
#[allow(dead_code)]
pub const LIVE_WAVE_HEIGHT: f32 = 16.0;

/// Motion durations from `FloatingPlayer.qml` & `RoundIconButton.qml` (ms).
/// Kept as spec constants until GPUI transition animations are wired.
#[allow(dead_code)]
pub const MORPH_GEOMETRY_DURATION_MS: u32 = 280;
#[allow(dead_code)]
pub const OPACITY_FADE_DURATION_MS: u32 = 150;
#[allow(dead_code)]
pub const VOLUME_CAPSULE_DURATION_MS: u32 = 220;
#[allow(dead_code)]
pub const VOLUME_SLIDER_OPACITY_DURATION_MS: u32 = 170;
#[allow(dead_code)]
pub const DISC_ROTATION_DURATION_MS: u32 = 30_000;
#[allow(dead_code)]
pub const BUTTON_SCALE_DURATION_MS: u32 = 120;
#[allow(dead_code)]
pub const BUTTON_HOLD_DURATION_MS: u32 = 700;
#[allow(dead_code)]
pub const BUTTON_GLYPH_ROTATION_DURATION_MS: u32 = 180;

/// Width reserved for the retained Meliora row-2 extras slot (not part of QML `FloatingPlayer.qml`):
/// - Inline (`>= 880px`): divider `1` + gap `6` + 3×`22` + 3×`4` + ReplayGain `25` = `110px`, height `27px` (`mt(2)+25`)
/// - Popover (`< 880px`): divider `1` + gap `6` + `⋯` button `22` = `29px`, height `22px`
pub const MELIORA_EXTRAS_INLINE_MIN_VIEWPORT: f32 = 880.0;
pub const MELIORA_EXTRAS_INLINE_WIDTH: f32 = 110.0;
pub const MELIORA_EXTRAS_INLINE_HEIGHT: f32 = 27.0;
pub const MELIORA_EXTRAS_INLINE_TOP: f32 = 53.0;
pub const MELIORA_EXTRAS_POPOVER_WIDTH: f32 = 29.0;
pub const MELIORA_EXTRAS_POPOVER_HEIGHT: f32 = 22.0;
pub const MELIORA_EXTRAS_POPOVER_TOP: f32 = 56.0;
pub const MELIORA_EXTRAS_GAP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[allow(dead_code)]
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    #[allow(dead_code)]
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    #[cfg(test)]
    pub fn overlaps_x(self, other: Self) -> bool {
        self.x < other.right() && other.x < self.right()
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandState {
    Expanded,
    Collapsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandLayoutTier {
    /// `viewport_width >= 1040` (`ui/bootstrap/Main.qml:10` minimum window width). Exact QML formulas.
    QmlExact,
    /// `626 <= viewport_width < 1040` (e.g. `800×600`, `1000×660`). Still exact QML formulas with zero overlap.
    QmlNarrow,
    /// `viewport_width < 626`: below QML's geometric symmetric feasibility bound; tightens controls without hiding any.
    FallbackCompact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandExtrasPolicy {
    /// Pure `FloatingPlayer.qml` layout with zero extra Meliora controls.
    #[allow(dead_code)]
    None,
    /// Keep inherited Meliora controls (`lyrics`, `desktop-lyrics`, `immersive`, `replaygain`) accessible in row 2.
    MelioraRetained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandExtrasPlacement {
    #[allow(dead_code)]
    None,
    Inline,
    Popover,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeCapsuleGeometry {
    pub width: f32,
    #[allow(dead_code)]
    pub collapsed_height: f32,
    pub expanded_height: f32,
    pub corner_radius: f32,
    pub value_y: f32,
    pub value_px: f32,
    pub slider_y: f32,
    pub slider_width: f32,
    pub slider_height: f32,
    #[allow(dead_code)]
    pub mute_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandExpandedGeometry {
    pub tier: IslandLayoutTier,
    pub edge_margin: f32,
    #[allow(dead_code)]
    pub island_width: f32,
    pub island_height: f32,
    pub corner_radius: f32,
    pub cover: Rect,
    pub cover_corner_radius: f32,
    pub track_info: Rect,
    pub button_size: f32,
    pub button_glyph_size: f32,
    pub transport_gap: f32,
    pub right_gap: f32,
    #[allow(dead_code)]
    pub right_margin: f32,
    pub transport: Rect,
    pub right_group: Rect,
    pub volume_capsule: VolumeCapsuleGeometry,
    /// Pure `FloatingPlayer.qml` row-2 bounds (no Meliora extras slot).
    #[allow(dead_code)]
    pub qml_current_time: Rect,
    #[allow(dead_code)]
    pub qml_progress_bar: Rect,
    #[allow(dead_code)]
    pub qml_remaining_time: Rect,
    #[allow(dead_code)]
    pub qml_live_wave: Rect,
    pub time_label_px: f32,
    pub progress_track_thickness: f32,
    pub progress_track_radius: f32,
    pub progress_gap: f32,
    #[allow(dead_code)]
    pub show_duration_label: bool,
    #[allow(dead_code)]
    pub show_remaining_time: bool,
    pub show_sample_rate_badge: bool,
    pub extras_placement: IslandExtrasPlacement,
    pub extras_slot: Option<Rect>,
    /// Bounds actually rendered by `Scrubber` (`current_time + gap + progress_bar + gap + remaining_time`).
    pub active_scrubber_row: Rect,
    #[allow(dead_code)]
    pub active_current_time: Rect,
    #[allow(dead_code)]
    pub active_progress_bar: Rect,
    #[allow(dead_code)]
    pub active_remaining_time: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandCollapsedGeometry {
    pub edge_margin: f32,
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub cover: Rect,
    pub cover_corner_radius: f32,
    pub play_pause: Rect,
    pub play_pause_glyph_size: f32,
    pub expand: Rect,
    pub expand_glyph_size: f32,
}

/// Sanitize a window viewport width; non-finite values fall back to `QML_MIN_WINDOW_WIDTH`.
pub fn sanitize_viewport_width(viewport_width: f32) -> f32 {
    if viewport_width.is_finite() {
        viewport_width.max(0.0)
    } else {
        QML_MIN_WINDOW_WIDTH
    }
}

/// `components/RoundIconButton.qml:16`
pub fn round_icon_glyph_size(diameter: f32) -> f32 {
    diameter * BUTTON_GLYPH_RATIO
}

/// `components/FloatingPlayer.qml:43-50,83-84,128-143,393-427`
pub fn compute_collapsed_geometry() -> IslandCollapsedGeometry {
    let cover_y = (HEIGHT_COLLAPSED - COVER_SIZE_COLLAPSED) / 2.0;
    IslandCollapsedGeometry {
        edge_margin: EDGE_MARGIN,
        width: COLLAPSED_WIDTH,
        height: HEIGHT_COLLAPSED,
        corner_radius: CORNER_RADIUS_COLLAPSED,
        cover: Rect::new(
            COVER_X_COLLAPSED,
            cover_y,
            COVER_SIZE_COLLAPSED,
            COVER_SIZE_COLLAPSED,
        ),
        cover_corner_radius: COVER_RADIUS_COLLAPSED,
        play_pause: Rect::new(
            COLLAPSED_PLAY_X,
            COLLAPSED_PLAY_Y,
            COLLAPSED_PLAY_DIAMETER,
            COLLAPSED_PLAY_DIAMETER,
        ),
        play_pause_glyph_size: round_icon_glyph_size(COLLAPSED_PLAY_DIAMETER),
        expand: Rect::new(
            COLLAPSED_EXPAND_X,
            COLLAPSED_EXPAND_Y,
            COLLAPSED_EXPAND_DIAMETER,
            COLLAPSED_EXPAND_DIAMETER,
        ),
        expand_glyph_size: round_icon_glyph_size(COLLAPSED_EXPAND_DIAMETER),
    }
}

/// Compute expanded floating island geometry relative to the island's outer box (`0..island_width`, `0..80`).
pub fn compute_expanded_geometry(
    viewport_width: f32,
    extras_policy: IslandExtrasPolicy,
) -> IslandExpandedGeometry {
    let viewport_width = sanitize_viewport_width(viewport_width);
    let island_width = (viewport_width - 2.0 * EDGE_MARGIN).max(0.0);

    let tier = if viewport_width >= QML_MIN_WINDOW_WIDTH {
        IslandLayoutTier::QmlExact
    } else if viewport_width >= QML_SYMMETRIC_MIN_VIEWPORT_WIDTH {
        IslandLayoutTier::QmlNarrow
    } else {
        IslandLayoutTier::FallbackCompact
    };

    let (button_size, transport_gap, right_gap, right_margin) = match tier {
        IslandLayoutTier::QmlExact | IslandLayoutTier::QmlNarrow => (
            BUTTON_DIAMETER_EXPANDED,
            TRANSPORT_SPACING,
            RIGHT_SPACING,
            RIGHT_MARGIN,
        ),
        IslandLayoutTier::FallbackCompact => (28.0, 4.0, 4.0, EDGE_MARGIN),
    };

    let transport_width =
        TRANSPORT_BUTTON_COUNT * button_size + (TRANSPORT_BUTTON_COUNT - 1.0) * transport_gap;
    let right_group_width =
        RIGHT_BUTTON_COUNT * button_size + (RIGHT_BUTTON_COUNT - 1.0) * right_gap;
    let right_group_x = (island_width - right_group_width - right_margin).max(0.0);

    let (transport_x, track_info_width) = match tier {
        IslandLayoutTier::QmlExact | IslandLayoutTier::QmlNarrow => {
            // `FloatingPlayer.qml:166`: width: Math.min(270, root.width / 2 - 190)
            // `FloatingPlayer.qml:194`: x: (root.width - width) / 2
            let info_w = TRACK_INFO_MAX_WIDTH
                .min(island_width / 2.0 - TRACK_INFO_CENTER_OFFSET)
                .max(0.0);
            let center_x = (island_width - transport_width) / 2.0;
            (center_x, info_w)
        }
        IslandLayoutTier::FallbackCompact => {
            let gap = 8.0;
            let tx = (right_group_x - gap - transport_width).max(0.0);
            let info_w = (tx - gap - TRACK_INFO_X).max(0.0);
            (tx, info_w)
        }
    };

    let cover_y = (HEIGHT_EXPANDED - COVER_SIZE_EXPANDED) / 2.0;
    let cover = Rect::new(
        COVER_X_EXPANDED,
        cover_y,
        COVER_SIZE_EXPANDED,
        COVER_SIZE_EXPANDED,
    );
    let track_info = Rect::new(
        TRACK_INFO_X,
        TRACK_INFO_Y,
        track_info_width,
        TRACK_INFO_HEIGHT,
    );
    let transport = Rect::new(transport_x, ROW1_Y, transport_width, button_size);
    let right_group = Rect::new(right_group_x, ROW1_Y, right_group_width, button_size);

    let volume_capsule = VolumeCapsuleGeometry {
        width: button_size,
        collapsed_height: button_size,
        expanded_height: VOLUME_CAPSULE_HEIGHT_EXPANDED,
        corner_radius: button_size / 2.0,
        value_y: VOLUME_VALUE_Y,
        value_px: VOLUME_VALUE_PIXEL_SIZE,
        slider_y: VOLUME_SLIDER_Y,
        slider_width: VOLUME_SLIDER_WIDTH,
        slider_height: (VOLUME_CAPSULE_HEIGHT_EXPANDED - VOLUME_SLIDER_HEIGHT_INSET).max(0.0),
        mute_y: VOLUME_CAPSULE_HEIGHT_EXPANDED - button_size,
    };

    // Pure `FloatingPlayer.qml:429-497` row-2 coordinates.
    let qml_current_time = Rect::new(
        CURRENT_TIME_X,
        CURRENT_TIME_Y,
        CURRENT_TIME_WIDTH,
        CURRENT_TIME_HEIGHT,
    );
    let qml_remaining_x = (island_width - REMAINING_TIME_WIDTH - RIGHT_MARGIN).max(0.0);
    let qml_remaining_time = Rect::new(
        qml_remaining_x,
        REMAINING_TIME_Y,
        REMAINING_TIME_WIDTH,
        REMAINING_TIME_HEIGHT,
    );
    let qml_progress_x = qml_current_time.right() + PROGRESS_BAR_GAP;
    let qml_progress_width = (qml_remaining_x - qml_progress_x - PROGRESS_BAR_GAP).max(0.0);
    let qml_progress_bar = Rect::new(
        qml_progress_x,
        PROGRESS_BAR_Y,
        qml_progress_width,
        PROGRESS_BAR_HEIGHT,
    );
    let qml_live_wave = Rect::new(
        LIVE_WAVE_X,
        LIVE_WAVE_Y,
        (island_width - LIVE_WAVE_X - LIVE_WAVE_RIGHT_MARGIN).max(0.0),
        LIVE_WAVE_HEIGHT,
    );

    let (extras_placement, extras_slot, scrubber_right_edge) = match extras_policy {
        IslandExtrasPolicy::None => (
            IslandExtrasPlacement::None,
            None,
            qml_remaining_time.right(),
        ),
        IslandExtrasPolicy::MelioraRetained => {
            if viewport_width >= MELIORA_EXTRAS_INLINE_MIN_VIEWPORT {
                let x = (island_width - RIGHT_MARGIN - MELIORA_EXTRAS_INLINE_WIDTH).max(0.0);
                let slot = Rect::new(
                    x,
                    MELIORA_EXTRAS_INLINE_TOP,
                    MELIORA_EXTRAS_INLINE_WIDTH,
                    MELIORA_EXTRAS_INLINE_HEIGHT,
                );
                (
                    IslandExtrasPlacement::Inline,
                    Some(slot),
                    (x - MELIORA_EXTRAS_GAP).max(CURRENT_TIME_X),
                )
            } else {
                let x = (island_width - RIGHT_MARGIN - MELIORA_EXTRAS_POPOVER_WIDTH).max(0.0);
                let slot = Rect::new(
                    x,
                    MELIORA_EXTRAS_POPOVER_TOP,
                    MELIORA_EXTRAS_POPOVER_WIDTH,
                    MELIORA_EXTRAS_POPOVER_HEIGHT,
                );
                (
                    IslandExtrasPlacement::Popover,
                    Some(slot),
                    (x - MELIORA_EXTRAS_GAP).max(CURRENT_TIME_X),
                )
            }
        }
    };

    let active_scrubber_width = (scrubber_right_edge - CURRENT_TIME_X).max(0.0);
    let active_scrubber_row = Rect::new(
        CURRENT_TIME_X,
        CURRENT_TIME_Y,
        active_scrubber_width,
        CURRENT_TIME_HEIGHT,
    );
    let active_remaining_x =
        (active_scrubber_row.right() - REMAINING_TIME_WIDTH).max(CURRENT_TIME_X);
    let active_remaining_time = Rect::new(
        active_remaining_x,
        REMAINING_TIME_Y,
        REMAINING_TIME_WIDTH,
        REMAINING_TIME_HEIGHT,
    );
    let active_progress_width = (active_remaining_x - qml_progress_x - PROGRESS_BAR_GAP).max(0.0);
    let active_progress_bar = Rect::new(
        qml_progress_x,
        PROGRESS_BAR_Y,
        active_progress_width,
        PROGRESS_BAR_HEIGHT,
    );

    IslandExpandedGeometry {
        tier,
        edge_margin: EDGE_MARGIN,
        island_width,
        island_height: HEIGHT_EXPANDED,
        corner_radius: CORNER_RADIUS_EXPANDED,
        cover,
        cover_corner_radius: COVER_RADIUS_EXPANDED,
        track_info,
        button_size,
        button_glyph_size: round_icon_glyph_size(button_size),
        transport_gap,
        right_gap,
        right_margin,
        transport,
        right_group,
        volume_capsule,
        qml_current_time,
        qml_progress_bar,
        qml_remaining_time,
        qml_live_wave,
        time_label_px: TIME_LABEL_PIXEL_SIZE,
        progress_track_thickness: PROGRESS_TRACK_THICKNESS,
        progress_track_radius: PROGRESS_TRACK_RADIUS,
        progress_gap: PROGRESS_BAR_GAP,
        show_duration_label: false,
        show_remaining_time: true,
        show_sample_rate_badge: tier != IslandLayoutTier::FallbackCompact,
        extras_placement,
        extras_slot,
        active_scrubber_row,
        active_current_time: qml_current_time,
        active_progress_bar,
        active_remaining_time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx(actual: f32, expected: f32, label: &str) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "{label}: actual={actual}, expected={expected}"
        );
    }

    #[test]
    fn collapsed_geometry_matches_qml_floating_player() {
        let g = compute_collapsed_geometry();
        assert_approx(g.edge_margin, 14.0, "edge_margin");
        assert_approx(g.width, 166.0, "width");
        assert_approx(g.height, 62.0, "height");
        assert_approx(g.corner_radius, 31.0, "corner_radius");
        assert_eq!(g.cover, Rect::new(10.0, 8.0, 46.0, 46.0));
        assert_approx(g.cover_corner_radius, 23.0, "cover_corner_radius");
        assert_eq!(g.play_pause, Rect::new(66.0, 10.0, 42.0, 42.0));
        assert_approx(g.play_pause_glyph_size, 42.0 * 0.52, "play_pause_glyph");
        assert_eq!(g.expand, Rect::new(120.0, 13.0, 36.0, 36.0));
        assert_approx(g.expand_glyph_size, 36.0 * 0.52, "expand_glyph");
        assert!(!g.cover.overlaps_x(g.play_pause));
        assert!(!g.play_pause.overlaps_x(g.expand));
        assert!(g.expand.right() <= g.width);
    }

    #[test]
    fn expanded_qml_baseline_matrix_matches_exact_formulas() {
        // `(window_width, window_height, expected_tier, expected_info_w)`
        let cases = [
            (800.0_f32, 600.0_f32, IslandLayoutTier::QmlNarrow, 196.0),
            (1000.0, 660.0, IslandLayoutTier::QmlNarrow, 270.0),
            (1040.0, 709.0, IslandLayoutTier::QmlExact, 270.0),
            (1200.0, 740.0, IslandLayoutTier::QmlExact, 270.0),
            (2560.0, 1600.0, IslandLayoutTier::QmlExact, 270.0),
        ];

        for (win_w, win_h, tier, expected_info_w) in cases {
            let g = compute_expanded_geometry(win_w, IslandExtrasPolicy::None);
            let expected_island_w = win_w - 2.0 * 14.0;
            let expected_island_y = win_h - 80.0 - 14.0;

            assert_eq!(g.tier, tier, "win={win_w}x{win_h}");
            assert_approx(g.edge_margin, 14.0, "edge_margin");
            assert_approx(g.island_width, expected_island_w, "island_width");
            assert_approx(g.island_height, 80.0, "island_height");
            assert_approx(g.corner_radius, 18.0, "corner_radius");
            assert!(expected_island_y > 0.0);

            assert_eq!(g.cover, Rect::new(14.0, 14.0, 52.0, 52.0));
            assert_approx(g.cover_corner_radius, 11.0, "cover_corner_radius");
            assert_eq!(g.track_info, Rect::new(94.0, 15.0, expected_info_w, 40.0));

            assert_approx(g.button_size, 34.0, "button_size");
            assert_approx(g.button_glyph_size, 34.0 * 0.52, "button_glyph_size");
            assert_approx(g.transport_gap, 12.0, "transport_gap");
            assert_approx(g.right_gap, 12.0, "right_gap");
            assert_approx(g.right_margin, 18.0, "right_margin");

            assert_eq!(
                g.transport,
                Rect::new((expected_island_w - 126.0) / 2.0, 10.0, 126.0, 34.0)
            );
            assert_eq!(
                g.right_group,
                Rect::new(expected_island_w - 218.0 - 18.0, 10.0, 218.0, 34.0)
            );

            // Pure QML volume capsule
            assert_approx(g.volume_capsule.width, 34.0, "capsule_w");
            assert_approx(
                g.volume_capsule.collapsed_height,
                34.0,
                "capsule_collapsed_h",
            );
            assert_approx(
                g.volume_capsule.expanded_height,
                144.0,
                "capsule_expanded_h",
            );
            assert_approx(g.volume_capsule.corner_radius, 17.0, "capsule_r");
            assert_approx(g.volume_capsule.value_y, 9.0, "capsule_value_y");
            assert_approx(g.volume_capsule.value_px, 11.0, "capsule_value_px");
            assert_approx(g.volume_capsule.slider_y, 32.0, "capsule_slider_y");
            assert_approx(g.volume_capsule.slider_width, 18.0, "capsule_slider_w");
            assert_approx(g.volume_capsule.slider_height, 70.0, "capsule_slider_h");
            assert_approx(g.volume_capsule.mute_y, 110.0, "capsule_mute_y");

            // Pure QML row 2 (no duration label, remaining time always visible)
            assert!(!g.show_duration_label);
            assert!(g.show_remaining_time);
            assert_approx(g.time_label_px, 10.0, "time_label_px");
            assert_approx(g.progress_track_thickness, 4.0, "track_thickness");
            assert_approx(g.progress_track_radius, 2.0, "track_radius");
            assert_eq!(g.qml_current_time, Rect::new(94.0, 60.0, 42.0, 18.0));
            assert_eq!(
                g.qml_remaining_time,
                Rect::new(expected_island_w - 66.0, 60.0, 48.0, 18.0)
            );
            assert_eq!(
                g.qml_progress_bar,
                Rect::new(144.0, 64.0, expected_island_w - 218.0, 14.0)
            );
            assert_eq!(
                g.qml_live_wave,
                Rect::new(94.0, 62.0, expected_island_w - 116.0, 16.0)
            );

            assert_eq!(g.extras_placement, IslandExtrasPlacement::None);
            assert_eq!(g.extras_slot, None);
            assert_eq!(g.active_current_time, g.qml_current_time);
            assert_eq!(g.active_progress_bar, g.qml_progress_bar);
            assert_eq!(g.active_remaining_time, g.qml_remaining_time);
        }
    }

    #[test]
    fn exact_qml_order_and_zero_overlap_across_all_widths() {
        for width in [
            480.0_f32, 560.0, 625.0, 626.0, 640.0, 720.0, 800.0, 879.0, 880.0, 1000.0, 1039.0,
            1040.0, 1200.0, 1600.0, 2560.0,
        ] {
            let g = compute_expanded_geometry(width, IslandExtrasPolicy::MelioraRetained);

            // Row 1 strict left-to-right order: cover -> track_info -> transport -> right_group
            assert!(
                g.cover.right() <= g.track_info.x,
                "width={width}: cover overlaps info"
            );
            assert!(
                g.track_info.right() <= g.transport.x,
                "width={width}: info overlaps transport ({:?} vs {:?})",
                g.track_info,
                g.transport
            );
            assert!(
                g.transport.right() <= g.right_group.x,
                "width={width}: transport overlaps right ({:?} vs {:?})",
                g.transport,
                g.right_group
            );
            assert!(
                g.right_group.right() <= g.island_width,
                "width={width}: right overflows island"
            );

            // Row 2 strict left-to-right order: current_time -> progress_bar -> remaining_time -> extras
            assert!(
                g.cover.right() <= g.active_current_time.x,
                "width={width}: cover overlaps current time"
            );
            assert!(
                g.active_current_time.right() <= g.active_progress_bar.x,
                "width={width}: current time overlaps progress"
            );
            assert!(
                g.active_progress_bar.right() <= g.active_remaining_time.x,
                "width={width}: progress overlaps remaining"
            );
            let slot = g.extras_slot.expect("MelioraRetained reserves extras slot");
            assert!(
                g.active_remaining_time.right() <= slot.x,
                "width={width}: remaining overlaps extras"
            );
            assert!(
                slot.right() <= g.island_width,
                "width={width}: extras overflows island"
            );
            assert!(g.show_remaining_time);
            assert!(!g.show_duration_label);
            assert!(
                g.active_progress_bar.width > 100.0,
                "width={width}: progress too narrow"
            );
        }
    }

    #[test]
    fn meliora_retained_extras_placement_matches_breakpoint_and_width() {
        let g800 = compute_expanded_geometry(800.0, IslandExtrasPolicy::MelioraRetained);
        assert_eq!(g800.extras_placement, IslandExtrasPlacement::Popover);
        assert_eq!(g800.extras_slot, Some(Rect::new(725.0, 56.0, 29.0, 22.0)));
        assert_eq!(
            g800.active_remaining_time,
            Rect::new(669.0, 60.0, 48.0, 18.0)
        );
        assert_eq!(
            g800.active_progress_bar,
            Rect::new(144.0, 64.0, 517.0, 14.0)
        );

        let g1040 = compute_expanded_geometry(1040.0, IslandExtrasPolicy::MelioraRetained);
        assert_eq!(g1040.extras_placement, IslandExtrasPlacement::Inline);
        assert_eq!(g1040.extras_slot, Some(Rect::new(884.0, 53.0, 110.0, 27.0)));
        assert_eq!(
            g1040.active_remaining_time,
            Rect::new(828.0, 60.0, 48.0, 18.0)
        );
        assert_eq!(
            g1040.active_progress_bar,
            Rect::new(144.0, 64.0, 676.0, 14.0)
        );

        let g2560 = compute_expanded_geometry(2560.0, IslandExtrasPolicy::MelioraRetained);
        assert_eq!(g2560.extras_placement, IslandExtrasPlacement::Inline);
        assert_eq!(
            g2560.extras_slot,
            Some(Rect::new(2404.0, 53.0, 110.0, 27.0))
        );
        assert_eq!(
            g2560.active_remaining_time,
            Rect::new(2348.0, 60.0, 48.0, 18.0)
        );
        assert_eq!(
            g2560.active_progress_bar,
            Rect::new(144.0, 64.0, 2196.0, 14.0)
        );
    }

    #[test]
    fn symmetric_threshold_boundary_and_invalid_widths_are_safe() {
        assert_eq!(
            compute_expanded_geometry(625.0, IslandExtrasPolicy::None).tier,
            IslandLayoutTier::FallbackCompact
        );
        let at_626 = compute_expanded_geometry(626.0, IslandExtrasPolicy::None);
        assert_eq!(at_626.tier, IslandLayoutTier::QmlNarrow);
        assert_approx(at_626.transport.right(), at_626.right_group.x, "626 touch");
        assert_approx(at_626.track_info.width, 109.0, "626 info width");

        let nan_geom = compute_expanded_geometry(f32::NAN, IslandExtrasPolicy::None);
        assert_eq!(nan_geom.tier, IslandLayoutTier::QmlExact);
        assert_approx(nan_geom.island_width, 1012.0, "nan defaults to QML min");

        let inf_geom = compute_expanded_geometry(f32::INFINITY, IslandExtrasPolicy::None);
        assert_eq!(inf_geom.tier, IslandLayoutTier::QmlExact);
        assert_approx(inf_geom.island_width, 1012.0, "inf defaults to QML min");

        let neg_geom = compute_expanded_geometry(-100.0, IslandExtrasPolicy::MelioraRetained);
        assert_eq!(neg_geom.tier, IslandLayoutTier::FallbackCompact);
        assert_approx(neg_geom.island_width, 0.0, "negative clamps to 0");
        assert!(neg_geom.track_info.width >= 0.0);
        assert!(neg_geom.active_progress_bar.width >= 0.0);
    }

    #[test]
    fn normal_window_radius_is_concentric_with_expanded_island() {
        assert_approx(
            NORMAL_WINDOW_CORNER_RADIUS,
            CORNER_RADIUS_EXPANDED + EDGE_MARGIN,
            "concentric window radius",
        );
    }
}
