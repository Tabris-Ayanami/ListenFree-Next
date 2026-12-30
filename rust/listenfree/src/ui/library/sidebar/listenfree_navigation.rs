//! Pure layout, navigation-order, animation, and header-spacing helpers for
//! the ListenFree-style main shell sidebar and header.
//!
//! Kept free of `gpui`, `meliora_*`, and `cntp_i18n` imports so it can be
//! unit-tested directly with `rustc --edition=2024 --test -D warnings`.

/// Expanded sidebar width from ListenFree `AppShell.qml` (`sidebarWidth: 216`).
pub(crate) const SIDEBAR_EXPANDED_WIDTH: f32 = 216.0;
/// Collapsed sidebar width from ListenFree `AppShell.qml` (`sidebarWidth: 76`).
pub(crate) const SIDEBAR_COLLAPSED_WIDTH: f32 = 76.0;
/// Resizable minimum width preserved from upstream Meliora (`min_size(175.0)`).
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 175.0;
/// Resizable maximum width preserved from upstream Meliora (`max_size(350.0)`).
pub(crate) const SIDEBAR_MAX_WIDTH: f32 = 350.0;
/// Outer horizontal margin inside the sidebar (`16px` so collapsed inner width
/// is `76 - 2 * 16 = 44`, matching `SIDEBAR_ITEM_HEIGHT` for a 44×44 square pill).
pub(crate) const SIDEBAR_CONTENT_MARGIN: f32 = 16.0;
/// Navigation button height (`44px` so collapsed nav buttons, top toggle, and
/// bottom queue cover rows form identical `44×44` squares).
pub(crate) const SIDEBAR_ITEM_HEIGHT: f32 = 44.0;
/// Navigation button corner radius (`AppShell.qml`: `radius: 12`).
pub(crate) const SIDEBAR_ITEM_RADIUS: f32 = 12.0;
/// Vertical gap between navigation items (`AppShell.qml`: `spacing: 6`).
pub(crate) const SIDEBAR_ITEM_GAP: f32 = 6.0;
/// Collapsed inner slot width (`76 - 2 * 16 = 44`). Every left-edge anchor in
/// the sidebar sits centered inside this 44px band so icons and queue covers
/// remain at an invariant window X across the entire 216 <-> 76px tween while
/// only the sidebar's right boundary sweeps over the labels.
pub(crate) const SIDEBAR_COLLAPSED_INNER_WIDTH: f32 =
    SIDEBAR_COLLAPSED_WIDTH - 2.0 * SIDEBAR_CONTENT_MARGIN;
/// Primary navigation icon size (`AppShell.qml`: `IconGlyph { width: 20; height: 20 }`).
pub(crate) const SIDEBAR_ICON_SIZE: f32 = 20.0;
/// Fixed nav icon left padding (`(44 - 20) / 2 = 12`, window X = 28, center = 38).
pub(crate) const SIDEBAR_ICON_LEFT: f32 =
    (SIDEBAR_COLLAPSED_INNER_WIDTH - SIDEBAR_ICON_SIZE) / 2.0;
/// Label starts right at the collapsed inner right edge (`12 + 20 + 12 = 44`) so
/// the sweeping right edge cleanly finishes clipping text right where it stops.
pub(crate) const SIDEBAR_LABEL_LEFT: f32 = SIDEBAR_COLLAPSED_INNER_WIDTH;
pub(crate) const SIDEBAR_LABEL_RIGHT: f32 = 8.0;
pub(crate) const SIDEBAR_LABEL_GAP: f32 =
    SIDEBAR_LABEL_LEFT - SIDEBAR_ICON_LEFT - SIDEBAR_ICON_SIZE;
pub(crate) const SIDEBAR_BRAND_ICON_SIZE: f32 = 22.0;
/// Fixed brand icon left padding (`(44 - 22) / 2 = 11`, window X = 27, center = 38).
pub(crate) const SIDEBAR_BRAND_ICON_LEFT: f32 =
    (SIDEBAR_COLLAPSED_INNER_WIDTH - SIDEBAR_BRAND_ICON_SIZE) / 2.0;
pub(crate) const SIDEBAR_BRAND_LABEL_GAP: f32 =
    SIDEBAR_LABEL_LEFT - SIDEBAR_BRAND_ICON_LEFT - SIDEBAR_BRAND_ICON_SIZE;
/// Queue cover thumbnail size (`36px`) and fixed left padding (`(44 - 36) / 2 = 4`),
/// giving exact `4px` uniform padding and concentric corners (`8 + 4 = 12`) inside
/// each `44×44` collapsed queue row.
pub(crate) const SIDEBAR_QUEUE_COVER_SIZE: f32 = 36.0;
pub(crate) const SIDEBAR_QUEUE_COVER_LEFT: f32 =
    (SIDEBAR_COLLAPSED_INNER_WIDTH - SIDEBAR_QUEUE_COVER_SIZE) / 2.0;
/// Section label row height (`AppShell.qml`: `SectionLabel { height: 18 }`).
pub(crate) const SIDEBAR_SECTION_HEIGHT: f32 = 18.0;
/// QML column starts at (58−32)/2, then brand 32 + gap 6 + spacer 12 + gap 6.
/// Windows/Linux GPUI header already occupies 58px, so the body starts 11px later.
pub(crate) const SIDEBAR_BODY_TOP_INSET: f32 =
    (TOOLBAR_HEIGHT - TOOLBAR_CONTROL_HEIGHT) / 2.0
    + TOOLBAR_CONTROL_HEIGHT + 2.0 * SIDEBAR_ITEM_GAP + 12.0 - TOOLBAR_HEIGHT;
pub(crate) const SIDEBAR_LIST_SPACER_HEIGHT: f32 = 8.0;
/// Horizontal pill divider dimensions shown when the sidebar is collapsed.
pub(crate) const SIDEBAR_COLLAPSED_PILL_WIDTH: f32 = 30.0;
pub(crate) const SIDEBAR_COLLAPSED_PILL_HEIGHT: f32 = 2.0;
/// Sidebar collapse/expand tween duration (`AppShell.qml`: `220ms`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SIDEBAR_TWEEN_DURATION_MS: f32 = 220.0;
/// Slower unhurried sidebar expand/collapse duration under Elegant motion style.
pub(crate) const SIDEBAR_TWEEN_DURATION_ELEGANT_MS: f32 = 360.0;
/// Snappy sidebar expand/collapse duration under Bright motion style.
pub(crate) const SIDEBAR_TWEEN_DURATION_BRIGHT_MS: f32 = 200.0;
/// Interpolated widths where expanded text labels finish fading near the
/// collapsed stop after the sidebar's right boundary sweeps over them.
const SIDEBAR_LABEL_FADE_START: f32 = 78.0;
const SIDEBAR_LABEL_FADE_END: f32 = 112.0;
/// Disabled navigation item opacity matching ListenFree / queue conventions.
pub(crate) const SIDEBAR_DISABLED_OPACITY: f32 = 0.48;

/// Top bar height from ListenFree `AppTheme.qml` (`toolbarHeight: 58`).
pub(crate) const TOOLBAR_HEIGHT: f32 = 58.0;
/// Top bar control height from ListenFree `AppTheme.qml` (`toolbarControlHeight: 32`).
pub(crate) const TOOLBAR_CONTROL_HEIGHT: f32 = 32.0;
/// Top bar horizontal padding inside the area right of the sidebar extension.
pub(crate) const HEADER_PADDING_X: f32 = 16.0;
/// Spacing between controls in the top bar right cluster (`AppShell.qml`: `spacing: 10`).
pub(crate) const HEADER_RIGHT_GAP: f32 = 10.0;
/// Spacing between traffic-light window controls (`WindowTrafficButton.qml` + `AppShell.qml`).
pub(crate) const TRAFFIC_HIT_WIDTH: f32 = 22.0;
#[cfg_attr(any(target_os = "macos"), allow(dead_code))]
pub(crate) const TRAFFIC_DOT_SIZE: f32 = 18.0;
pub(crate) const TRAFFIC_BUTTON_GAP: f32 = 10.0;
/// macOS left traffic-light spacer preserved from upstream `window_header.rs`.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub(crate) const MACOS_TRAFFIC_LIGHT_SPACER: f32 = 72.0;

/// Primary navigation order matching ListenFree `AppShell.qml` lines 892–898.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrimaryNavKey {
    Discover,
    Playlists,
    Radio,
    Songs,
    Albums,
    Artists,
    MyFavorites,
}

/// Fixed top-level navigation order required by ListenFree product spec.
pub(crate) const PRIMARY_NAV_ORDER: [PrimaryNavKey; 7] = [
    PrimaryNavKey::Discover,
    PrimaryNavKey::Playlists,
    PrimaryNavKey::Radio,
    PrimaryNavKey::Songs,
    PrimaryNavKey::Albums,
    PrimaryNavKey::Artists,
    PrimaryNavKey::MyFavorites,
];

/// Returns whether a primary navigation item has a real wired route in the
/// current feature configuration. Unwired online-only entries stay visible and
/// honestly disabled instead of presenting placeholder content.
pub(crate) const fn primary_nav_enabled(key: PrimaryNavKey, has_kugou_feature: bool) -> bool {
    match key {
        PrimaryNavKey::Discover | PrimaryNavKey::Playlists => has_kugou_feature,
        PrimaryNavKey::Radio => false,
        PrimaryNavKey::Songs
        | PrimaryNavKey::Albums
        | PrimaryNavKey::Artists
        | PrimaryNavKey::MyFavorites => true,
    }
}

/// Normalizes a stored sidebar width against the untouched upstream default
/// (`225px`) so fresh sessions open at ListenFree's `216px` without clobbering
/// a width the user explicitly dragged to.
pub(crate) fn resolve_initial_sidebar_width(stored_width: f32, upstream_default: f32) -> f32 {
    if !stored_width.is_finite() || (stored_width - upstream_default).abs() < 0.01 {
        SIDEBAR_EXPANDED_WIDTH
    } else {
        stored_width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
    }
}

/// Returns the authoritative target width for the current collapsed state.
pub(crate) fn compute_sidebar_target_width(collapsed: bool, expanded_width: f32) -> f32 {
    if collapsed {
        SIDEBAR_COLLAPSED_WIDTH
    } else if expanded_width.is_finite() {
        expanded_width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
    } else {
        SIDEBAR_EXPANDED_WIDTH
    }
}

/// Cubic ease-in-out curve matching `AppShell.qml` (`Easing.InOutCubic`).
pub(crate) fn ease_in_out_cubic(progress: f32) -> f32 {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Gentler cubic-bezier(0.38, 0.0, 0.18, 1.0) curve for Elegant sidebar fold.
pub(crate) fn ease_elegant_sidebar(progress: f32) -> f32 {
    let x = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..16 {
        let t = (lo + hi) * 0.5;
        let u = 1.0 - t;
        let bx = 3.0 * u * u * t * 0.38 + 3.0 * u * t * t * 0.18 + t * t * t;
        if bx < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    let u = 1.0 - t;
    3.0 * u * t * t + t * t * t
}

/// Computes remaining tween duration in milliseconds, scaling proportionally
/// for mid-animation reversals and returning `0` when reduced motion is active
/// or the delta is already negligible.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn compute_tween_duration_ms(from: f32, to: f32, reduced_motion: bool) -> u64 {
    compute_tween_duration_ms_with_base(from, to, reduced_motion, SIDEBAR_TWEEN_DURATION_MS)
}

pub(crate) fn compute_tween_duration_ms_for_style(
    from: f32,
    to: f32,
    reduced_motion: bool,
    bright: bool,
) -> u64 {
    let base = if bright {
        SIDEBAR_TWEEN_DURATION_BRIGHT_MS
    } else {
        SIDEBAR_TWEEN_DURATION_ELEGANT_MS
    };
    compute_tween_duration_ms_with_base(from, to, reduced_motion, base)
}

fn compute_tween_duration_ms_with_base(
    from: f32,
    to: f32,
    reduced_motion: bool,
    base_ms: f32,
) -> u64 {
    if reduced_motion || !from.is_finite() || !to.is_finite() {
        return 0;
    }
    let delta = (to - from).abs();
    if delta <= 0.1 {
        return 0;
    }
    let full_span = (SIDEBAR_EXPANDED_WIDTH - SIDEBAR_COLLAPSED_WIDTH).max(1.0);
    let fraction = (delta / full_span).clamp(0.0, 1.0);
    (base_ms * fraction).round() as u64
}

/// Advances a sidebar width tween and reports `(next_width, finished)`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn interpolate_sidebar_width(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
) -> (f32, bool) {
    interpolate_sidebar_width_with_style(from, to, elapsed_ms, duration_ms, true)
}

pub(crate) fn interpolate_sidebar_width_with_style(
    from: f32,
    to: f32,
    elapsed_ms: f32,
    duration_ms: f32,
    bright: bool,
) -> (f32, bool) {
    if !from.is_finite()
        || !to.is_finite()
        || !elapsed_ms.is_finite()
        || !duration_ms.is_finite()
        || duration_ms <= 0.0
        || elapsed_ms >= duration_ms
    {
        return (to, true);
    }
    let progress = (elapsed_ms.max(0.0) / duration_ms).clamp(0.0, 1.0);
    let eased = if bright {
        ease_in_out_cubic(progress)
    } else {
        ease_elegant_sidebar(progress)
    };
    let next = from + (to - from) * eased;
    if progress >= 1.0 || (next - to).abs() <= 0.05 {
        (to, true)
    } else {
        (next, false)
    }
}

/// Derived visual metrics for the sidebar at a given interpolated width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SidebarVisuals {
    pub(crate) show_labels: bool,
    pub(crate) label_opacity: f32,
    pub(crate) show_collapsed_pill: bool,
    pub(crate) item_width: f32,
}

pub(crate) fn compute_sidebar_visuals(current_width: f32, collapsed: bool) -> SidebarVisuals {
    let width = if current_width.is_finite() {
        current_width.max(SIDEBAR_COLLAPSED_WIDTH)
    } else if collapsed {
        SIDEBAR_COLLAPSED_WIDTH
    } else {
        SIDEBAR_EXPANDED_WIDTH
    };
    let inner_width = (width - 2.0 * SIDEBAR_CONTENT_MARGIN).max(SIDEBAR_COLLAPSED_INNER_WIDTH);
    let raw_opacity = ((width - SIDEBAR_LABEL_FADE_START)
        / (SIDEBAR_LABEL_FADE_END - SIDEBAR_LABEL_FADE_START))
        .clamp(0.0, 1.0);
    let label_opacity = if collapsed && width <= SIDEBAR_LABEL_FADE_START {
        0.0
    } else {
        raw_opacity
    };
    let show_labels = label_opacity > 0.01;
    let show_collapsed_pill = width <= SIDEBAR_COLLAPSED_WIDTH + 10.0;
    // Item width always tracks the continuous inner width (184 -> 44px) so the
    // left edge never jumps and only the right boundary glides across labels.
    let item_width = inner_width;
    SidebarVisuals {
        show_labels,
        label_opacity,
        show_collapsed_pill,
        item_width,
    }
}

/// Responsive layout metrics for the top bar search capsule so controls never
/// overlap at the `800px` minimum window width or on `2560px` ultrawide displays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeaderSearchMetrics {
    pub(crate) search_width: f32,
    pub(crate) show_shortcut_hint: bool,
}

pub(crate) fn compute_header_search_metrics(
    window_width: f32,
    sidebar_width: f32,
    has_traffic_controls: bool,
) -> HeaderSearchMetrics {
    let preferred = if window_width >= 1200.0 { 260.0 } else { 216.0 };
    compute_header_search_metrics_for_preferred(window_width,sidebar_width,has_traffic_controls,preferred)
}
pub(crate) fn compute_header_search_metrics_for_preferred(
    window_width:f32,sidebar_width:f32,has_traffic_controls:bool,preferred:f32
)->HeaderSearchMetrics {
    let window_w = if window_width.is_finite() {
        window_width.max(0.0)
    } else {
        1024.0
    };
    let sidebar_w = if sidebar_width.is_finite() {
        sidebar_width.clamp(0.0, SIDEBAR_MAX_WIDTH)
    } else {
        SIDEBAR_EXPANDED_WIDTH
    };

    // Space left after sidebar extension, horizontal padding, back+forward
    // buttons (2*32 + 2), theme+settings (2*32 + 10), traffic cluster (3*22 + 2*10),
    // and section gaps.
    let nav_arrows_w = 2.0 * TOOLBAR_CONTROL_HEIGHT + 2.0;
    let utility_w = 2.0 * TOOLBAR_CONTROL_HEIGHT + HEADER_RIGHT_GAP;
    let traffic_w = if has_traffic_controls {
        3.0 * TRAFFIC_HIT_WIDTH + 2.0 * TRAFFIC_BUTTON_GAP + HEADER_RIGHT_GAP
    } else {
        0.0
    };
    let inter_group_gaps = 2.0 * HEADER_RIGHT_GAP + 8.0;
    let available = (window_w
        - sidebar_w
        - 2.0 * HEADER_PADDING_X
        - nav_arrows_w
        - utility_w
        - traffic_w
        - inter_group_gaps)
        .max(0.0);

    let search_width = available.min(preferred).max(available.min(112.0));
    let show_shortcut_hint = search_width >= 188.0;
    HeaderSearchMetrics {
        search_width,
        show_shortcut_hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_navigation_matches_listenfree_order() {
        assert_eq!(
            PRIMARY_NAV_ORDER,
            [
                PrimaryNavKey::Discover,
                PrimaryNavKey::Playlists,
                PrimaryNavKey::Radio,
                PrimaryNavKey::Songs,
                PrimaryNavKey::Albums,
                PrimaryNavKey::Artists,
                PrimaryNavKey::MyFavorites,
            ]
        );
    }

    #[test]
    fn online_entries_stay_disabled_without_kugou_feature() {
        assert!(!primary_nav_enabled(PrimaryNavKey::Discover, false));
        assert!(!primary_nav_enabled(PrimaryNavKey::Playlists, false));
        assert!(!primary_nav_enabled(PrimaryNavKey::Radio, false));
        assert!(primary_nav_enabled(PrimaryNavKey::Songs, false));
        assert!(primary_nav_enabled(PrimaryNavKey::Albums, false));
        assert!(primary_nav_enabled(PrimaryNavKey::Artists, false));
        assert!(primary_nav_enabled(PrimaryNavKey::MyFavorites, false));

        assert!(primary_nav_enabled(PrimaryNavKey::Discover, true));
        assert!(primary_nav_enabled(PrimaryNavKey::Playlists, true));
        assert!(!primary_nav_enabled(PrimaryNavKey::Radio, true));
    }

    #[test]
    fn initial_width_adopts_listenfree_default_and_preserves_custom_size() {
        assert_eq!(resolve_initial_sidebar_width(225.0, 225.0), 216.0);
        assert_eq!(resolve_initial_sidebar_width(f32::NAN, 225.0), 216.0);
        assert_eq!(resolve_initial_sidebar_width(264.0, 225.0), 264.0);
        assert_eq!(resolve_initial_sidebar_width(120.0, 225.0), 175.0);
        assert_eq!(resolve_initial_sidebar_width(500.0, 225.0), 350.0);
    }

    #[test]
    fn target_width_handles_collapsed_expanded_and_invalid_values() {
        assert_eq!(compute_sidebar_target_width(true, 216.0), 76.0);
        assert_eq!(compute_sidebar_target_width(true, 300.0), 76.0);
        assert_eq!(compute_sidebar_target_width(false, 216.0), 216.0);
        assert_eq!(compute_sidebar_target_width(false, 280.0), 280.0);
        assert_eq!(compute_sidebar_target_width(false, f32::INFINITY), 216.0);
    }

    #[test]
    fn tween_scales_for_reversal_and_snaps_on_reduced_motion() {
        assert_eq!(compute_tween_duration_ms(216.0, 76.0, false), 220);
        assert_eq!(compute_tween_duration_ms(76.0, 216.0, false), 220);
        assert_eq!(compute_tween_duration_ms(146.0, 216.0, false), 110);
        assert_eq!(compute_tween_duration_ms(216.0, 76.0, true), 0);
        assert_eq!(compute_tween_duration_ms(216.0, 216.05, false), 0);
        assert_eq!(compute_tween_duration_ms_for_style(216.0, 76.0, false, false), 360);
        assert_eq!(compute_tween_duration_ms_for_style(216.0, 76.0, false, true), 200);
        assert_eq!(ease_elegant_sidebar(0.0), 0.0);
        assert_eq!(ease_elegant_sidebar(1.0), 1.0);
    }

    #[test]
    fn tween_interpolation_converges_and_stops_at_endpoint() {
        assert_eq!(ease_in_out_cubic(0.0), 0.0);
        assert_eq!(ease_in_out_cubic(0.5), 0.5);
        assert_eq!(ease_in_out_cubic(1.0), 1.0);
        assert_eq!(ease_in_out_cubic(f32::NAN), 1.0);

        let (start, done_start) = interpolate_sidebar_width(216.0, 76.0, 0.0, 220.0);
        assert!(!done_start);
        assert!((start - 216.0).abs() < 0.01);

        let (mid, done_mid) = interpolate_sidebar_width(216.0, 76.0, 110.0, 220.0);
        assert!(!done_mid);
        assert!((mid - 146.0).abs() < 0.5);

        let (end, done_end) = interpolate_sidebar_width(216.0, 76.0, 220.0, 220.0);
        assert!(done_end);
        assert_eq!(end, 76.0);

        let (snap, done_snap) = interpolate_sidebar_width(216.0, 76.0, 10.0, 0.0);
        assert!(done_snap);
        assert_eq!(snap, 76.0);
    }

    #[test]
    fn visuals_center_icons_when_collapsed_and_fade_labels_smoothly() {
        let collapsed = compute_sidebar_visuals(76.0, true);
        assert!(!collapsed.show_labels);
        assert_eq!(collapsed.label_opacity, 0.0);
        assert!(collapsed.show_collapsed_pill);
        assert_eq!(collapsed.item_width, 44.0);
        assert_eq!(collapsed.item_width, SIDEBAR_ITEM_HEIGHT);
        assert_eq!(SIDEBAR_CONTENT_MARGIN, 16.0);
        assert_eq!(SIDEBAR_ICON_LEFT, 12.0);
        assert_eq!(SIDEBAR_BRAND_ICON_LEFT, 11.0);
        assert_eq!(SIDEBAR_QUEUE_COVER_SIZE, 36.0);
        assert_eq!(SIDEBAR_QUEUE_COVER_LEFT, 4.0);
        // Verify exact center alignment inside 76px sidebar with fixed left anchors.
        let inner_x = SIDEBAR_CONTENT_MARGIN;
        let inner_w = SIDEBAR_COLLAPSED_WIDTH - 2.0 * SIDEBAR_CONTENT_MARGIN;
        assert_eq!(inner_x + SIDEBAR_ICON_LEFT + SIDEBAR_ICON_SIZE / 2.0, 38.0);
        assert_eq!(
            inner_x + SIDEBAR_BRAND_ICON_LEFT + SIDEBAR_BRAND_ICON_SIZE / 2.0,
            38.0
        );
        assert_eq!(
            inner_x + SIDEBAR_QUEUE_COVER_LEFT + SIDEBAR_QUEUE_COVER_SIZE / 2.0,
            38.0
        );
        let pill_center = inner_x
            + (inner_w - SIDEBAR_COLLAPSED_PILL_WIDTH) / 2.0
            + SIDEBAR_COLLAPSED_PILL_WIDTH / 2.0;
        assert_eq!(pill_center, 38.0);

        let mid = compute_sidebar_visuals(95.0, false);
        assert!(mid.show_labels);
        assert!(mid.label_opacity > 0.45 && mid.label_opacity < 0.55);
        assert!(!mid.show_collapsed_pill);

        let expanded = compute_sidebar_visuals(216.0, false);
        assert!(expanded.show_labels);
        assert_eq!(expanded.label_opacity, 1.0);
        assert!(!expanded.show_collapsed_pill);
        assert_eq!(expanded.item_width, 184.0);
        assert_eq!(SIDEBAR_ICON_SIZE, 20.0);
        assert_eq!(SIDEBAR_ITEM_RADIUS, 12.0);
        assert_eq!(SIDEBAR_ITEM_GAP, 6.0);
        assert_eq!(SIDEBAR_SECTION_HEIGHT, 18.0);
        assert_eq!(SIDEBAR_COLLAPSED_PILL_HEIGHT, 2.0);
        assert!(SIDEBAR_DISABLED_OPACITY > 0.4 && SIDEBAR_DISABLED_OPACITY < 0.6);
    }

    #[test]
    fn qml_nav_icon_and_label_coordinates_at_stable_endpoints() {
        for window_width in [800.0, 1000.0, 1200.0, 2560.0] {
            let sidebar = compute_sidebar_target_width(false, SIDEBAR_EXPANDED_WIDTH);
            let row = compute_sidebar_visuals(sidebar, false);
            assert_eq!(row.item_width, 184.0);
            let first_top = TOOLBAR_HEIGHT + SIDEBAR_BODY_TOP_INSET;
            assert_eq!(first_top, 69.0);
            let section_top = first_top + 7.0 * SIDEBAR_ITEM_HEIGHT
                + 8.0 * SIDEBAR_ITEM_GAP + SIDEBAR_LIST_SPACER_HEIGHT;
            assert_eq!(section_top, 433.0);
            // Left anchor stays identical between expanded (216px) and collapsed (76px).
            let icon_window_x = SIDEBAR_CONTENT_MARGIN + SIDEBAR_ICON_LEFT;
            assert_eq!(icon_window_x, 28.0);
            let label_x = SIDEBAR_ICON_LEFT + SIDEBAR_ICON_SIZE + SIDEBAR_LABEL_GAP;
            assert_eq!(label_x, SIDEBAR_COLLAPSED_INNER_WIDTH);
            assert_eq!(
                SIDEBAR_BRAND_ICON_LEFT + SIDEBAR_BRAND_ICON_SIZE + SIDEBAR_BRAND_LABEL_GAP,
                SIDEBAR_COLLAPSED_INNER_WIDTH
            );
            let collapsed = compute_sidebar_visuals(SIDEBAR_COLLAPSED_WIDTH, true);
            assert_eq!(collapsed.item_width, SIDEBAR_COLLAPSED_INNER_WIDTH);
            assert_eq!(SIDEBAR_CONTENT_MARGIN + SIDEBAR_ICON_LEFT, 28.0);
            assert!(window_width - sidebar >= 584.0);
        }
    }

    #[test]
    fn header_search_fits_without_overlap_from_800px_to_2560px() {
        let min_win_expanded = compute_header_search_metrics(800.0, 216.0, true);
        assert!(min_win_expanded.search_width >= 188.0);
        assert!(min_win_expanded.show_shortcut_hint);

        let min_win_collapsed = compute_header_search_metrics(800.0, 76.0, true);
        assert_eq!(min_win_collapsed.search_width, 216.0);

        let ultra_wide = compute_header_search_metrics(2560.0, 216.0, true);
        assert_eq!(ultra_wide.search_width, 260.0);
        assert!(ultra_wide.show_shortcut_hint);

        let mac_narrow = compute_header_search_metrics(800.0, MACOS_TRAFFIC_LIGHT_SPACER, false);
        assert!(mac_narrow.search_width >= 216.0);
        assert_eq!(TOOLBAR_HEIGHT, 58.0);
        assert_eq!(TRAFFIC_DOT_SIZE, 18.0);
    }
}
