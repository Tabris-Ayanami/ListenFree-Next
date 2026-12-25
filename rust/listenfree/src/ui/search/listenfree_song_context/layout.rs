//! Pure geometry, palette tokens, short-window scrolling math, and opacity
//! animation state for ListenFree's original `SongContextMenu` / `ContextMenu`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/ContextMenu.qml` (lines 49, 95-118, 136-170)
//! - `music_player_desktop/components/SongContextMenu.qml` (lines 19-33)
//! - `music_player_desktop/components/GlassSurface.qml` (lines 10-29)
//! - `music_player_desktop/components/AppTheme.qml` (lines 56, 80-86, 99, 101, 103, 108-109)
//!
//! Zero GPUI or external crate dependencies so this module compiles and tests
//! standalone under `rustc --edition=2024 --test -D warnings`.

/// Total action count in `SongContextMenu.qml:19-33`.
pub const MENU_ITEM_COUNT: usize = 10;

/// Exact separator placement (`edit_tags` at index 6, `remove_*` at index 8).
pub const DEFAULT_SEPARATORS: [bool; MENU_ITEM_COUNT] = [
    false, false, false, false, false, false, true, false, true, false,
];

/// Default menu width (`ContextMenu.qml:49, 97`).
pub const MENU_WIDTH: f32 = 218.0;
/// Viewport edge clamping inset on all four sides (`ContextMenu.qml:95-96, 98`).
pub const VIEWPORT_MARGIN: f32 = 8.0;
/// Scrollable viewport padding inside the popup surface (`ContextMenu.qml:98, 110-113`).
pub const INNER_PADDING: f32 = 6.0;
/// Action row height (`ContextMenu.qml:137, 152`).
pub const ROW_HEIGHT: f32 = 34.0;
/// Additional slot height reserved above items with `separatorBefore: true` (`ContextMenu.qml:137, 150`).
pub const SEPARATOR_HEIGHT: f32 = 7.0;
/// Horizontal inset for the `1px` separator line (`ContextMenu.qml:141, 143`).
pub const SEPARATOR_INSET_X: f32 = 8.0;
/// Vertical offset of the `1px` separator line inside the `7px` slot (`ContextMenu.qml:142`).
pub const SEPARATOR_OFFSET_Y: f32 = 3.0;
/// Thickness of the separator line (`ContextMenu.qml:144`).
pub const SEPARATOR_THICKNESS: f32 = 1.0;
/// Outer popup corner radius (`ContextMenu.qml:100`).
pub const POPUP_RADIUS: f32 = 14.0;
/// Action row hover highlight corner radius (`ContextMenu.qml:153`).
pub const ITEM_RADIUS: f32 = 8.0;
/// Horizontal text padding inside each action row (`ContextMenu.qml:160, 162`).
pub const ITEM_TEXT_MARGIN_X: f32 = 12.0;
/// Action label pixel size (`ContextMenu.qml:168`).
pub const FONT_PIXEL_SIZE: f32 = 13.0;

/// Implicit column height for 10 rows and 2 separators (`10 * 34 + 2 * 7 = 354`).
pub const DEFAULT_CONTENT_HEIGHT: f32 =
    (MENU_ITEM_COUNT as f32) * ROW_HEIGHT + 2.0 * SEPARATOR_HEIGHT;
/// Implicit popup height including top/bottom `6px` inner padding (`354 + 12 = 366`).
pub const DEFAULT_POPUP_HEIGHT: f32 = DEFAULT_CONTENT_HEIGHT + INNER_PADDING * 2.0;
/// Minimum viewport width required to keep the full `218px` width with `8px` side margins.
pub const NARROW_VIEWPORT_WIDTH_THRESHOLD: f32 = MENU_WIDTH + VIEWPORT_MARGIN * 2.0;

/// Popup enter opacity fade base duration (`ContextMenu.qml:105`).
pub const ENTER_DURATION_BASE_MS: f32 = 120.0;
/// Popup exit opacity fade base duration (`ContextMenu.qml:106`).
pub const EXIT_DURATION_BASE_MS: f32 = 100.0;
/// Motion scale for `AppTheme.motionStyle === "Bright"` (`AppTheme.qml:82`).
pub const BRIGHT_MOTION_SCALE: f32 = 0.72;
/// Motion scale for `AppTheme.motionStyle === "Elegant"` (`AppTheme.qml:82`).
pub const ELEGANT_MOTION_SCALE: f32 = 1.0;

/// `GlassSurface.shadowOpacity` passed by `ContextMenu.qml:103`.
pub const SHADOW_OPACITY: f32 = 0.16;
/// `GlassSurface.shadowOffset` when `frosted` defaults to `false` (`GlassSurface.qml:14, 18`).
pub const SHADOW_OFFSET_Y: f32 = 7.0;
/// Subtle outer shadow blur fallback until the shared GPU glass pipeline is wired.
pub const SHADOW_BLUR_RADIUS: f32 = 16.0;

// ---------------------------------------------------------------------------
// Palette tokens (QML `#AARRGGBB` converted explicitly to GPUI `0xRRGGBBAA`)
// ---------------------------------------------------------------------------

/// `AppTheme.cardStrong` light `#f2ffffff`.
pub const CARD_STRONG_LIGHT_RGBA: u32 = 0xFF_FF_FF_F2;
/// `AppTheme.cardStrong` dark `#f02d3740`.
pub const CARD_STRONG_DARK_RGBA: u32 = 0x2D_37_40_F0;
/// `AppTheme.border` light `#8fffffff`.
pub const BORDER_LIGHT_RGBA: u32 = 0xFF_FF_FF_8F;
/// `AppTheme.border` dark `#56ffffff`.
pub const BORDER_DARK_RGBA: u32 = 0xFF_FF_FF_56;
/// `AppTheme.divider` light `#26000000`.
pub const DIVIDER_LIGHT_RGBA: u32 = 0x00_00_00_26;
/// `AppTheme.divider` dark `#2effffff`.
pub const DIVIDER_DARK_RGBA: u32 = 0xFF_FF_FF_2E;

/// `AppTheme.textPrimary` light `#20262b`.
pub const TEXT_PRIMARY_LIGHT_RGB: u32 = 0x20_26_2B;
/// `AppTheme.textPrimary` dark `#f3f6f8`.
pub const TEXT_PRIMARY_DARK_RGB: u32 = 0xF3_F6_F8;
/// `AppTheme.textMuted` light `#858d93`.
pub const TEXT_MUTED_LIGHT_RGB: u32 = 0x85_8D_93;
/// `AppTheme.textMuted` dark `#89959f`.
pub const TEXT_MUTED_DARK_RGB: u32 = 0x89_95_9F;

/// Enabled destructive text (`ContextMenu.qml:166`: `"#ff5f57"`).
pub const DESTRUCTIVE_TEXT_RGB: u32 = 0xFF_5F_57;
/// Enabled normal row hover background (`ContextMenu.qml:155`: `"#146b747d"`).
pub const HOVER_NORMAL_RGBA: u32 = 0x6B_74_7D_14;
/// Enabled destructive row hover background (`ContextMenu.qml:155`: `"#14d93025"`).
pub const HOVER_DESTRUCTIVE_RGBA: u32 = 0xD9_30_25_14;

/// Resolved colors for `ListenFreeSongContextMenu`.
///
/// Both the exact QML translucent `surface_tint_rgba` and an opaque
/// `surface_fallback_rgba` are exposed so Dot can swap in the shared GPU
/// glass sampling layer without changing layout or text tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongContextPalette {
    pub dark_mode: bool,
    pub surface_tint_rgba: u32,
    pub surface_fallback_rgba: u32,
    pub edge_rgba: u32,
    pub divider_rgba: u32,
    pub text_primary_rgb: u32,
    pub text_muted_rgb: u32,
    pub destructive_text_rgb: u32,
    pub hover_normal_rgba: u32,
    pub hover_destructive_rgba: u32,
    pub shadow_opacity: f32,
    pub shadow_offset_y: f32,
    pub shadow_blur_radius: f32,
}

impl SongContextPalette {
    pub const fn resolve(dark_mode: bool) -> Self {
        let surface_tint_rgba = if dark_mode {
            CARD_STRONG_DARK_RGBA
        } else {
            CARD_STRONG_LIGHT_RGBA
        };
        Self {
            dark_mode,
            surface_tint_rgba,
            surface_fallback_rgba: surface_tint_rgba | 0xFF,
            edge_rgba: if dark_mode {
                BORDER_DARK_RGBA
            } else {
                BORDER_LIGHT_RGBA
            },
            divider_rgba: if dark_mode {
                DIVIDER_DARK_RGBA
            } else {
                DIVIDER_LIGHT_RGBA
            },
            text_primary_rgb: if dark_mode {
                TEXT_PRIMARY_DARK_RGB
            } else {
                TEXT_PRIMARY_LIGHT_RGB
            },
            text_muted_rgb: if dark_mode {
                TEXT_MUTED_DARK_RGB
            } else {
                TEXT_MUTED_LIGHT_RGB
            },
            destructive_text_rgb: DESTRUCTIVE_TEXT_RGB,
            hover_normal_rgba: HOVER_NORMAL_RGBA,
            hover_destructive_rgba: HOVER_DESTRUCTIVE_RGBA,
            shadow_opacity: SHADOW_OPACITY,
            shadow_offset_y: SHADOW_OFFSET_Y,
            shadow_blur_radius: SHADOW_BLUR_RADIUS,
        }
    }

    /// Matches `ContextMenu.qml:165-166`: disabled always wins over destructive.
    pub const fn item_text_rgb(&self, enabled: bool, destructive: bool) -> u32 {
        if !enabled {
            self.text_muted_rgb
        } else if destructive {
            self.destructive_text_rgb
        } else {
            self.text_primary_rgb
        }
    }

    /// Matches `ContextMenu.qml:154-156`: hover/highlight fill only appears for enabled rows.
    pub const fn item_bg_rgba(&self, enabled: bool, destructive: bool, active_visual: bool) -> u32 {
        if active_visual && enabled {
            if destructive {
                self.hover_destructive_rgba
            } else {
                self.hover_normal_rgba
            }
        } else {
            0x00_00_00_00
        }
    }
}

// ---------------------------------------------------------------------------
// Sanitization & rectangle helpers
// ---------------------------------------------------------------------------

#[inline]
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

#[inline]
pub fn finite_non_negative(value: f32) -> f32 {
    finite_or(value, 0.0).max(0.0)
}

/// Axis-aligned rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl MenuRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px.is_finite()
            && py.is_finite()
            && px >= self.x
            && px <= self.right()
            && py >= self.y
            && py <= self.bottom()
    }
}

/// Geometry of a single menu entry within the inner scrollable column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuItemSlotLayout {
    pub index: usize,
    pub separator_before: bool,
    /// Full delegate box (`separator_height` + `ROW_HEIGHT`).
    pub slot_rect: MenuRect,
    /// `1px` divider line when `separator_before` is true.
    pub separator_line_rect: Option<MenuRect>,
    /// Interactive `34px` rounded row surface.
    pub row_rect: MenuRect,
}

/// Complete popup, viewport, scroll, and item-slot geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongContextMenuLayout {
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub popup: MenuRect,
    pub inner_viewport: MenuRect,
    pub content_height: f32,
    pub max_scroll_y: f32,
    pub needs_scroll: bool,
    /// `true` when `viewport_width < 234px` and width had to shrink below `218px`
    /// to prevent right-edge overflow inside tiny windows.
    pub width_clamped_for_narrow_viewport: bool,
    pub items: [MenuItemSlotLayout; MENU_ITEM_COUNT],
}

/// Computes the implicit column height for a separator mask.
pub fn content_height_for_separators(separators: &[bool]) -> f32 {
    separators.iter().fold(0.0, |acc, &sep| {
        acc + ROW_HEIGHT + if sep { SEPARATOR_HEIGHT } else { 0.0 }
    })
}

/// Computes clamped popup geometry following `ContextMenu.qml:95-115`.
///
/// At normal viewport sizes (`width >= 234px`), width stays strictly `218px` and
/// both axes clamp to `[8, viewport - size - 8]`. On ultra-narrow windows
/// (`width < 234px`), width shrinks cleanly to `max(0, width - 16)` so the popup
/// never clips past the right edge.
pub fn compute_menu_layout(
    anchor_x: f32,
    anchor_y: f32,
    viewport_width: f32,
    viewport_height: f32,
    separators: [bool; MENU_ITEM_COUNT],
) -> SongContextMenuLayout {
    let vw = finite_non_negative(viewport_width);
    let vh = finite_non_negative(viewport_height);
    let ax = finite_or(anchor_x, VIEWPORT_MARGIN);
    let ay = finite_or(anchor_y, VIEWPORT_MARGIN);

    let width_clamped = vw < NARROW_VIEWPORT_WIDTH_THRESHOLD;
    let popup_width = if width_clamped {
        (vw - VIEWPORT_MARGIN * 2.0).max(0.0)
    } else {
        MENU_WIDTH
    };

    let content_height = content_height_for_separators(&separators);
    let max_popup_height = (vh - VIEWPORT_MARGIN * 2.0).max(0.0);
    let popup_height = (content_height + INNER_PADDING * 2.0)
        .min(max_popup_height)
        .max(0.0);

    let popup_x = if vw >= popup_width + VIEWPORT_MARGIN * 2.0 {
        ax.min(vw - popup_width - VIEWPORT_MARGIN)
            .max(VIEWPORT_MARGIN)
    } else {
        // Only reachable when vw < 16px and popup_width == 0.
        vw.min(VIEWPORT_MARGIN).max(0.0)
    };
    let popup_y = if vh >= popup_height + VIEWPORT_MARGIN * 2.0 {
        ay.min(vh - popup_height - VIEWPORT_MARGIN)
            .max(VIEWPORT_MARGIN)
    } else {
        // Only reachable when vh < 16px and popup_height == 0.
        vh.min(VIEWPORT_MARGIN).max(0.0)
    };

    let inner_width = (popup_width - INNER_PADDING * 2.0).max(0.0);
    let inner_height = (popup_height - INNER_PADDING * 2.0).max(0.0);
    let inner_x = (popup_x + INNER_PADDING).min(popup_x + popup_width);
    let inner_y = (popup_y + INNER_PADDING).min(popup_y + popup_height);

    let max_scroll_y = if inner_width > 0.0 && inner_height > 0.0 {
        (content_height - inner_height).max(0.0)
    } else {
        0.0
    };
    let separator_width = (inner_width - SEPARATOR_INSET_X * 2.0).max(0.0);

    let mut y = 0.0_f32;
    let items = std::array::from_fn(|index| {
        let sep = separators[index];
        let sep_h = if sep { SEPARATOR_HEIGHT } else { 0.0 };
        let slot_h = sep_h + ROW_HEIGHT;
        let slot_rect = MenuRect::new(0.0, y, inner_width, slot_h);
        let separator_line_rect = sep.then_some(MenuRect::new(
            SEPARATOR_INSET_X,
            y + SEPARATOR_OFFSET_Y,
            separator_width,
            SEPARATOR_THICKNESS,
        ));
        let row_rect = MenuRect::new(0.0, y + sep_h, inner_width, ROW_HEIGHT);
        y += slot_h;
        MenuItemSlotLayout {
            index,
            separator_before: sep,
            slot_rect,
            separator_line_rect,
            row_rect,
        }
    });

    SongContextMenuLayout {
        viewport_width: vw,
        viewport_height: vh,
        popup: MenuRect::new(popup_x, popup_y, popup_width, popup_height),
        inner_viewport: MenuRect::new(inner_x, inner_y, inner_width, inner_height),
        content_height,
        max_scroll_y,
        needs_scroll: max_scroll_y > 0.0,
        width_clamped_for_narrow_viewport: width_clamped,
        items,
    }
}

/// Clamps vertical scroll offset into `[0, max_scroll_y]`.
pub fn clamp_scroll_y(scroll_y: f32, max_scroll_y: f32) -> f32 {
    let max_y = finite_non_negative(max_scroll_y);
    finite_or(scroll_y, 0.0).clamp(0.0, max_y)
}

/// Scrolls the inner column just enough so `slot` is completely visible.
/// Moving upward keeps any leading separator visible inside the viewport.
pub fn ensure_item_visible(
    current_scroll_y: f32,
    slot: &MenuItemSlotLayout,
    inner_viewport_height: f32,
    max_scroll_y: f32,
) -> f32 {
    let vp_h = finite_non_negative(inner_viewport_height);
    let max_y = finite_non_negative(max_scroll_y);
    if max_y <= 0.0 || vp_h <= 0.0 {
        return 0.0;
    }
    let current = clamp_scroll_y(current_scroll_y, max_y);
    let top = slot.slot_rect.y;
    let bottom = slot.row_rect.bottom();

    let target = if bottom > current + vp_h {
        bottom - vp_h
    } else if top < current {
        top
    } else {
        current
    };
    clamp_scroll_y(target, max_y)
}

// ---------------------------------------------------------------------------
// Motion timing (`AppTheme.qml:80-86`, `ContextMenu.qml:105-106`)
// ---------------------------------------------------------------------------

/// Motion settings mirroring `AppTheme.motionEnabled` / `motionStyle` plus OS reduced-motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuMotionConfig {
    pub motion_enabled: bool,
    /// `true` corresponds to `AppTheme.motionStyle === "Bright"` (`0.72` scale).
    pub bright_style: bool,
    pub reduced_motion: bool,
}

impl Default for MenuMotionConfig {
    fn default() -> Self {
        Self {
            motion_enabled: true,
            bright_style: false,
            reduced_motion: false,
        }
    }
}

impl MenuMotionConfig {
    #[inline]
    pub const fn allows_animation(self) -> bool {
        self.motion_enabled && !self.reduced_motion
    }

    #[inline]
    pub const fn scale(self) -> f32 {
        if self.bright_style {
            BRIGHT_MOTION_SCALE
        } else {
            ELEGANT_MOTION_SCALE
        }
    }
}

/// Computes `AppTheme.duration(baseMs)` honoring `motion_enabled` and `reduced_motion`.
pub fn effective_duration_ms(base_ms: f32, config: MenuMotionConfig) -> f32 {
    if !config.allows_animation() || !base_ms.is_finite() || base_ms <= 0.0 {
        return 0.0;
    }
    (base_ms * config.scale()).round().max(0.0)
}

/// Linear opacity animator mirroring Qt Quick's `NumberAnimation { property: "opacity" }`.
///
/// Reversals scale remaining duration proportionally to remaining distance so rapid
/// close-during-open or reopen-during-close transitions stay continuous without jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpacityTransition {
    current: f32,
    start: f32,
    target: f32,
    start_ms: f64,
    duration_ms: f32,
    active: bool,
}

impl Default for OpacityTransition {
    fn default() -> Self {
        Self::closed()
    }
}

impl OpacityTransition {
    pub const fn closed() -> Self {
        Self {
            current: 0.0,
            start: 0.0,
            target: 0.0,
            start_ms: 0.0,
            duration_ms: 0.0,
            active: false,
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
    pub const fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn is_visible(&self, opened: bool) -> bool {
        opened || self.active || self.current > 0.001
    }

    /// Forces an immediate value without scheduling animation frames.
    pub fn snap(&mut self, value: f32) {
        let clamped = finite_or(value, 0.0).clamp(0.0, 1.0);
        self.current = clamped;
        self.start = clamped;
        self.target = clamped;
        self.duration_ms = 0.0;
        self.active = false;
    }

    /// Starts fading from `self.current` toward `target` over `base_duration_ms`.
    pub fn start_to(&mut self, target: f32, full_duration_ms: f32, now_ms: f64) {
        let clamped_target = finite_or(target, 0.0).clamp(0.0, 1.0);
        let distance = (clamped_target - self.current).abs();
        let dur = finite_non_negative(full_duration_ms);
        if dur <= 0.0 || distance <= 1.0e-5 || !now_ms.is_finite() {
            self.snap(clamped_target);
            return;
        }
        // Scale short/reversed travel proportionally so speed remains consistent.
        let scaled_dur = (dur * distance).max(1.0);
        self.start = self.current;
        self.target = clamped_target;
        self.start_ms = now_ms;
        self.duration_ms = scaled_dur;
        self.active = true;
    }

    /// Restarts an enter fade cleanly from `0.0 -> 1.0` (used on open/reopen).
    pub fn restart_enter(&mut self, full_duration_ms: f32, now_ms: f64) {
        let dur = finite_non_negative(full_duration_ms);
        if dur <= 0.0 || !now_ms.is_finite() {
            self.snap(1.0);
            return;
        }
        self.current = 0.0;
        self.start = 0.0;
        self.target = 1.0;
        self.start_ms = now_ms;
        self.duration_ms = dur;
        self.active = true;
    }

    /// Advances the transition to `now_ms`, returning the clamped opacity.
    pub fn tick(&mut self, now_ms: f64) -> f32 {
        if !self.active {
            return self.current;
        }
        if !now_ms.is_finite() || self.duration_ms <= 0.0 {
            self.snap(self.target);
            return self.current;
        }
        let elapsed = (now_ms - self.start_ms).max(0.0) as f32;
        let t = (elapsed / self.duration_ms).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.snap(self.target);
        } else {
            self.current = (self.start + (self.target - self.start) * t).clamp(0.0, 1.0);
        }
        self.current
    }
}
