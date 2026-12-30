//! Pure layout geometry, category model, filter matching, and `90ms` color
//! animation helpers for the ListenFree-style `SettingsWindow` shell.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/SettingsPage.qml`
//!   - lines 15-39: `matchingCategories`, `matches`, `selectMatchingCategory`,
//!     scroll reset on category change
//!   - lines 72-88: `categories` & `categoryDescriptions` (exact 11-item order)
//!   - lines 194-199: `surfaceColor`, `sidebarColor`, `panelColor`, text colors
//!   - lines 461-525: `categoryPane` (223px, pad 24/22, spacing 3, title 27px
//!     DemiBold + bottom 12, item 34px/r9/text 13px left 13, 90ms color anim,
//!     spacer 7, return pill 144×34/r17)
//!   - lines 527-560: `scroll` / `body` (x223, body x29/y23/w-58, bottom +36,
//!     spacing 13, title 28px Medium, description 12px + bottom 4)
//!   - lines 1689-1709: `UnavailableCard` (height 132, r14, padX 28, title 15px
//!     DemiBold, description 11px)
//! - `music_player_desktop/components/SettingsGroup.qml` (lines 30-60)
//! - `music_player_desktop/components/AppTheme.qml` (lines 59-64, 93-96)
//!
//! Kept free of `gpui`, `meliora_*`, `cntp_i18n`, and external crate imports so
//! it can be compiled and tested standalone via:
//! `rustc --edition=2024 --test -D warnings listenfree_shell_layout.rs`.

#![cfg_attr(not(test), allow(dead_code))]

// ---------------------------------------------------------------------------
// Exact QML constants (SettingsPage.qml, SettingsGroup.qml, AppTheme.qml)
// ---------------------------------------------------------------------------

/// Compact Settings left category rail width sized to fit category labels
/// cleanly without wasting horizontal space.
pub(crate) const CATEGORY_PANE_WIDTH: f32 = 156.0;
/// Left & right horizontal padding inside `categoryPane`.
pub(crate) const CATEGORY_PANE_PAD_X: f32 = 14.0;
/// `anchors.topMargin: 22` (`SettingsPage.qml:472`).
pub(crate) const CATEGORY_PANE_PAD_TOP: f32 = 22.0;
/// Symmetric bottom inset so scrolled bottom controls stay off the window edge.
pub(crate) const CATEGORY_PANE_PAD_BOTTOM: f32 = 22.0;
/// `Column.spacing: 3` (`SettingsPage.qml:473`).
pub(crate) const CATEGORY_ITEM_SPACING: f32 = 3.0;

/// `"设置"` header (`SettingsPage.qml:475-482`).
pub(crate) const CATEGORY_TITLE_FONT_SIZE: f32 = 27.0;
pub(crate) const CATEGORY_TITLE_LINE_HEIGHT: f32 = 34.0;
pub(crate) const CATEGORY_TITLE_BOTTOM_PAD: f32 = 12.0;

/// Category delegate (`SettingsPage.qml:493-505`).
pub(crate) const CATEGORY_ITEM_HEIGHT: f32 = 34.0;
pub(crate) const CATEGORY_ITEM_RADIUS: f32 = 9.0;
pub(crate) const CATEGORY_ITEM_TEXT_LEFT: f32 = 13.0;
pub(crate) const CATEGORY_ITEM_FONT_SIZE: f32 = 13.0;
/// `ColorAnimation { duration: AppTheme.duration(90) }` (`SettingsPage.qml:496`).
pub(crate) const CATEGORY_COLOR_DURATION_MS: f32 = 90.0;

/// Subtle divider between the 11 original QML categories and preserved Meliora
/// real sections (`Equalizer`, `Stats`, `Kugou`).
pub(crate) const CATEGORY_EXTRA_DIVIDER_HEIGHT: f32 = 1.0;
pub(crate) const CATEGORY_EXTRA_DIVIDER_MARGIN_Y: f32 = 6.0;

/// `Item { width: 1; height: 7 }` (`SettingsPage.qml:512`).
pub(crate) const CATEGORY_RETURN_SPACER_HEIGHT: f32 = 7.0;
/// Return-to-player pill (`SettingsPage.qml:513-523`).
pub(crate) const RETURN_BUTTON_WIDTH: f32 = 144.0;
pub(crate) const RETURN_BUTTON_HEIGHT: f32 = 34.0;
pub(crate) const RETURN_BUTTON_RADIUS: f32 = 17.0;
pub(crate) const RETURN_BUTTON_FONT_SIZE: f32 = 12.0;
pub(crate) const RETURN_ICON_SIZE: f32 = 12.0;
pub(crate) const RETURN_ICON_GAP: f32 = 4.0;

/// Right scroll pane & body (`SettingsPage.qml:527-560`).
pub(crate) const CONTENT_X: f32 = CATEGORY_PANE_WIDTH;
pub(crate) const BODY_PAD_X: f32 = 29.0;
pub(crate) const BODY_PAD_TOP: f32 = 23.0;
/// `scroll.contentHeight: body.height + 36` (`SettingsPage.qml:533`).
pub(crate) const BODY_BOTTOM_PAD: f32 = 36.0;
/// `body.spacing: 13` (`SettingsPage.qml:543`).
pub(crate) const BODY_SPACING: f32 = 13.0;
/// Reserved extra gutter when `always_show_scrollbars` is enabled.
pub(crate) const SCROLLBAR_ALWAYS_VISIBLE_GUTTER: f32 = 10.0;

/// Content page title & description (`SettingsPage.qml:545-560`).
pub(crate) const PAGE_TITLE_FONT_SIZE: f32 = 28.0;
pub(crate) const PAGE_TITLE_LINE_HEIGHT: f32 = 34.0;
pub(crate) const PAGE_DESC_FONT_SIZE: f32 = 12.0;
pub(crate) const PAGE_DESC_LINE_HEIGHT: f32 = 17.0;
pub(crate) const PAGE_DESC_BOTTOM_PAD: f32 = 4.0;

/// `SettingsGroup.qml` card frame (`SettingsGroup.qml:39, 45, 52, 59-60`).
pub(crate) const GROUP_CARD_RADIUS: f32 = 14.0;
pub(crate) const GROUP_CARD_PAD: f32 = 16.0;

/// `UnavailableCard` (`SettingsPage.qml:1689-1709`).
pub(crate) const UNAVAILABLE_CARD_MIN_HEIGHT: f32 = 132.0;
pub(crate) const UNAVAILABLE_CARD_PAD_X: f32 = 28.0;
pub(crate) const UNAVAILABLE_CARD_PAD_Y: f32 = 20.0;
pub(crate) const UNAVAILABLE_CARD_GAP: f32 = 8.0;
pub(crate) const UNAVAILABLE_TITLE_FONT_SIZE: f32 = 15.0;
pub(crate) const UNAVAILABLE_DESC_FONT_SIZE: f32 = 11.0;

/// Existing window chrome dimensions (`window_header.rs:12`, `constants.rs:6`).
pub(crate) const WINDOW_HEADER_HEIGHT: f32 = 37.0;
pub(crate) const WINDOW_CLIENT_SHADOW_SIZE: f32 = 10.0;

/// Existing `StatsSettings` heatmap approximate width (`stats.rs:23-27`:
/// `24 + 2 + 53 * (9 + 2) = 609 px` for 53-week years).
pub(crate) const STATS_HEATMAP_APPROX_WIDTH: f32 = 24.0 + 2.0 + 53.0 * 11.0;

/// Sentinel `[frame] section=` index for an empty search result.
pub(crate) const EMPTY_FRAME_INDEX: u8 = 254;

// ---------------------------------------------------------------------------
// Categories (exact 11 ListenFree categories + 3 preserved Meliora sections)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SettingsCategory {
    // Original ListenFree `SettingsPage.qml:72-75` order (0..=10):
    General,
    Library,
    Playback,
    Appearance,
    Downloads,
    Sources,
    Accounts,
    Shortcuts,
    Backup,
    Other,
    About,
    // Preserved real Meliora sections kept separate so the 11 QML categories
    // retain exact order and Equalizer keeps strict !cacheable / fills_height:
    Equalizer,
    Stats,
    Kugou,
}

const ORIGINAL_CATEGORIES: &[SettingsCategory] = &[
    SettingsCategory::General,
    SettingsCategory::Library,
    SettingsCategory::Playback,
    SettingsCategory::Appearance,
    SettingsCategory::Downloads,
    SettingsCategory::Sources,
    SettingsCategory::Accounts,
    SettingsCategory::Shortcuts,
    SettingsCategory::Backup,
    SettingsCategory::Stats,
    SettingsCategory::Other,
    SettingsCategory::About,
];

impl SettingsCategory {
    pub(crate) fn visible_categories(_include_kugou: bool) -> &'static [Self] {
        ORIGINAL_CATEGORIES
    }

    /// True for the primary categories shown directly in Settings.
    pub(crate) fn is_qml_primary(self) -> bool {
        !self.is_extra_section()
    }

    /// True for extra Meliora-specific sections shown below the divider.
    /// Equalizer lives in the dedicated Audio Effects panel, not Settings;
    /// Listening Stats (`Stats`) is promoted into the main Settings list.
    pub(crate) fn is_extra_section(self) -> bool {
        matches!(self, Self::Equalizer | Self::Kugou)
    }

    /// True for QML categories that have no backing engine yet (rendered via
    /// an honest `UnavailableCard` with zero fake toggles/logins/persistence).
    pub(crate) fn is_unavailable(self) -> bool {
        matches!(self,Self::Downloads|Self::Accounts) && !cfg!(feature="online_sources")
    }

    /// True for sections that occupy full content height without outer scroll.
    pub(crate) fn fills_height(self) -> bool {
        matches!(self, Self::Equalizer)
    }

    /// Whether the section entity may stay alive across category switches.
    /// Equalizer MUST remain `false` so leaving it drops `EqualizerView` and
    /// decrements `spectrum_viewers`. Accounts likewise retire/wipe the modal
    /// and abort in-flight login validation as soon as that section is left.
    pub(crate) fn cacheable(self) -> bool {
        !matches!(self, Self::Equalizer | Self::Shortcuts | Self::Backup | Self::Accounts) && !self.is_unavailable()
    }

    /// Stable identifier used in logs and `[frame] section=` attribution.
    /// Existing section IDs (`interface`, `library`, `playback`, `equalizer`,
    /// `stats`, `kugou`, `about`, `sources`) remain unchanged.
    pub(crate) fn stable_id(self) -> &'static str {
        match self {
            Self::General => "interface",
            Self::Library => "library",
            Self::Playback => "playback",
            Self::Appearance => "appearance",
            Self::Downloads => "downloads",
            Self::Sources => "sources",
            Self::Accounts => "accounts",
            Self::Shortcuts => "shortcuts",
            Self::Backup => "backup",
            Self::Other => "other",
            Self::About => "about",
            Self::Equalizer => "equalizer",
            Self::Stats => "stats",
            Self::Kugou => "kugou",
        }
    }

    /// Unique GPUI element ID for the sidebar item.
    pub(crate) fn element_id(self) -> &'static str {
        match self {
            Self::General => "settings-category-general",
            Self::Library => "settings-category-library",
            Self::Playback => "settings-category-playback",
            Self::Appearance => "settings-category-appearance",
            Self::Downloads => "settings-category-downloads",
            Self::Sources => "settings-category-sources",
            Self::Accounts => "settings-category-accounts",
            Self::Shortcuts => "settings-category-shortcuts",
            Self::Backup => "settings-category-backup",
            Self::Other => "settings-category-other",
            Self::About => "settings-category-about",
            Self::Equalizer => "settings-category-equalizer",
            Self::Stats => "settings-category-stats",
            Self::Kugou => "settings-category-kugou",
        }
    }

    /// Numeric index stored in `SETTINGS_ACTIVE_SECTION_INDEX`. Values `0..=7`
    /// match legacy `SettingsSectionKind::index()` identically.
    pub(crate) fn frame_index(self) -> u8 {
        match self {
            Self::General => 0,
            Self::Library => 1,
            Self::Playback => 2,
            Self::Equalizer => 3,
            Self::Stats => 4,
            Self::Kugou => 5,
            Self::About => 6,
            Self::Sources => 7,
            Self::Appearance => 8,
            Self::Downloads => 9,
            Self::Accounts => 10,
            Self::Shortcuts => 11,
            Self::Backup => 12,
            Self::Other => 13,
        }
    }

    pub(crate) fn from_frame_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::General),
            1 => Some(Self::Library),
            2 => Some(Self::Playback),
            3 => Some(Self::Equalizer),
            4 => Some(Self::Stats),
            5 => Some(Self::Kugou),
            6 => Some(Self::About),
            7 => Some(Self::Sources),
            8 => Some(Self::Appearance),
            9 => Some(Self::Downloads),
            10 => Some(Self::Accounts),
            11 => Some(Self::Shortcuts),
            12 => Some(Self::Backup),
            13 => Some(Self::Other),
            _ => None,
        }
    }
}

/// Resolves `[frame] section=` from `SETTINGS_ACTIVE_SECTION_INDEX`.
pub(crate) fn frame_label_for_index(index: u8) -> &'static str {
    if index == EMPTY_FRAME_INDEX {
        "empty"
    } else {
        SettingsCategory::from_frame_index(index).map_or("closed", SettingsCategory::stable_id)
    }
}

// ---------------------------------------------------------------------------
// Palette tokens (Qt `#AARRGGBB` converted explicitly to GPUI `0xRRGGBBAA`)
// ---------------------------------------------------------------------------

/// Static surface palette mapped from `SettingsPage.qml`, `SettingsGroup.qml`,
/// and `AppTheme.qml` (no fake glass/blur; Dot owns the shared backdrop layer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SettingsShellPalette {
    /// Boxed chrome / card / pill polarity (tracks user Day/Night theme).
    pub(crate) is_dark: bool,
    /// Unboxed text / divider polarity directly over the background artwork.
    pub(crate) canvas_dark: bool,
    /// `page.surfaceColor` (`SettingsPage.qml:194`).
    pub(crate) surface_rgb: u32,
    /// `AppTheme.sidebarStart` / `sidebarEnd` (`AppTheme.qml:95-96`) give the
    /// sidebar subtle tonal separation so `canvasSelected` (`#50ffffff`) stays
    /// legible in light mode without live artwork glass.
    pub(crate) sidebar_start_rgb: u32,
    pub(crate) sidebar_end_rgb: u32,
    pub(crate) sidebar_divider_rgba: u32,
    /// `AppTheme.canvasText` / `canvasSecondary` (`AppTheme.qml:61-62`) for
    /// unboxed titles, descriptions, and unselected category labels.
    pub(crate) canvas_text_rgb: u32,
    pub(crate) canvas_secondary_rgb: u32,
    /// Foreground ink inside frosted `SettingsGroup` cards and selected pills
    /// (tracks `is_dark` so white cards always have crisp dark ink and dark
    /// cards always have crisp light ink).
    pub(crate) card_text_rgb: u32,
    pub(crate) card_secondary_rgb: u32,
    /// `AppTheme.canvasSelected` / `canvasHover` (`AppTheme.qml:63-64`).
    pub(crate) canvas_selected_rgba: u32,
    pub(crate) canvas_hover_rgba: u32,
    /// `page.panelColor` (`SettingsPage.qml:196`, exact upstream QML token).
    pub(crate) panel_rgba: u32,
    /// Luminous frosted glass card fill fed to `Material::GlassCard.tint(...)`.
    pub(crate) card_panel_rgba: u32,
    /// `SettingsGroup.qml:55` card border.
    pub(crate) card_border_rgba: u32,
    /// `AppTheme.divider` (`AppTheme.qml:109`).
    pub(crate) divider_rgba: u32,
    /// Return button (`SettingsPage.qml:517-519`).
    pub(crate) return_bg_rgba: u32,
    pub(crate) return_hover_bg_rgba: u32,
    pub(crate) return_border_rgb: u32,
    /// `UnavailableCard` (`SettingsPage.qml:1698, 1704-1705`).
    pub(crate) unavailable_border_rgb: u32,
    pub(crate) unavailable_title_rgb: u32,
    pub(crate) unavailable_desc_rgb: u32,
}

impl SettingsShellPalette {
    pub(crate) const fn for_theme(is_dark: bool) -> Self {
        Self::for_theme_and_canvas(is_dark, is_dark)
    }

    pub(crate) const fn for_theme_and_canvas(dark_mode: bool, canvas_dark: bool) -> Self {
        let (canvas_text_rgb, canvas_secondary_rgb, canvas_hover_rgba, divider_rgba) =
            if canvas_dark {
                (0xF9_FB_FF, 0xD4_DC_E5, 0xFF_FF_FF_12, 0xFF_FF_FF_2E)
            } else {
                (0x20_26_2B, 0x4E_58_64, 0xFF_FF_FF_24, 0x00_00_00_26)
            };
        if dark_mode {
            Self {
                is_dark: true,
                canvas_dark,
                surface_rgb: 0x20_2A_33,             // #202a33
                sidebar_start_rgb: 0x2B_33_3B,       // #2b333b
                sidebar_end_rgb: 0x22_2A_31,         // #222a31
                sidebar_divider_rgba: 0xFF_FF_FF_2E, // Qt #2effffff
                canvas_text_rgb,
                canvas_secondary_rgb,
                card_text_rgb: 0xF6_F9_FE,
                card_secondary_rgb: 0xD0_D8_E2,
                canvas_selected_rgba: 0xFF_FF_FF_28, // Qt #28ffffff
                canvas_hover_rgba,
                panel_rgba: 0x24_2C_35_98,           // Qt #98242c35
                card_panel_rgba: 0x1E_25_2F_CC,      // frosted dark charcoal card
                card_border_rgba: 0xFF_FF_FF_24,     // Qt #24ffffff
                divider_rgba,
                return_bg_rgba: 0xFF_FF_FF_28,       // AppTheme.canvasSelected
                return_hover_bg_rgba: 0xFF_FF_FF_28, // Qt #28ffffff
                return_border_rgb: 0x52_60_6B,       // #52606b
                unavailable_border_rgb: 0x63_48_4D,  // #63484d
                unavailable_title_rgb: 0xFF_9C_A6,   // #ff9ca6
                unavailable_desc_rgb: 0xD0_D8_E2,    // #d0d8e2 (page.secondaryText)
            }
        } else {
            Self {
                is_dark: false,
                canvas_dark,
                surface_rgb: 0xF5_F5_F7,             // #f5f5f7
                sidebar_start_rgb: 0xE7_ED_F3,       // #e7edf3
                sidebar_end_rgb: 0xE3_EA_F1,         // #e3eaf1
                sidebar_divider_rgba: 0x00_00_00_26, // Qt #26000000
                canvas_text_rgb,
                canvas_secondary_rgb,
                card_text_rgb: 0x16_1D_26,
                card_secondary_rgb: 0x3B_46_54,
                canvas_selected_rgba: 0xFF_FF_FF_50, // Qt #50ffffff
                canvas_hover_rgba,
                panel_rgba: 0xFF_FF_FF_AD,           // Qt #adffffff
                card_panel_rgba: 0xFF_FF_FF_CC,      // frosted luminous white card
                card_border_rgba: 0xFF_FF_FF_70,     // Qt #70ffffff
                divider_rgba,
                return_bg_rgba: 0xFF_FF_FF_50,       // AppTheme.canvasSelected
                return_hover_bg_rgba: 0xFF_FF_FF_FF, // #ffffff
                return_border_rgb: 0xD2_D6_DA,       // #d2d6da
                unavailable_border_rgb: 0xEF_D0_D4,  // #efd0d4
                unavailable_title_rgb: 0xC7_44_52,   // #c74452
                unavailable_desc_rgb: 0x46_54_63,    // #465463 (page.secondaryText)
            }
        }
    }

    pub(crate) fn category_bg_rgba(self, selected: bool, hovered: bool) -> u32 {
        if selected {
            self.canvas_selected_rgba
        } else if hovered {
            self.canvas_hover_rgba
        } else {
            // Preserve the white RGB channels when transparent so the 90ms fade
            // between idle and hover/selected never flashes dirty gray.
            self.canvas_hover_rgba & 0xFF_FF_FF_00
        }
    }
}

// ---------------------------------------------------------------------------
// 90ms linear ColorAnimation state (SettingsPage.qml:495-496)
// ---------------------------------------------------------------------------

pub(crate) fn lerp_rgba(from: u32, to: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let lerp_byte = |shift: u32| -> u32 {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
    };
    let mut from_rgb = from;
    let mut to_rgb = to;
    if (from & 0xFF) == 0 && (to & 0xFF) > 0 {
        from_rgb = to & 0xFF_FF_FF_00;
    } else if (to & 0xFF) == 0 && (from & 0xFF) > 0 {
        to_rgb = from & 0xFF_FF_FF_00;
    }
    let lerp_rgb_byte = |shift: u32| -> u32 {
        let a = ((from_rgb >> shift) & 0xFF) as f32;
        let b = ((to_rgb >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
    };
    (lerp_rgb_byte(24) << 24) | (lerp_rgb_byte(16) << 16) | (lerp_rgb_byte(8) << 8) | lerp_byte(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoryColorMotion {
    pub(crate) current_rgba: u32,
    pub(crate) target_rgba: u32,
    pub(crate) from_rgba: u32,
    pub(crate) started_ms: Option<f32>,
}

impl CategoryColorMotion {
    pub(crate) fn new(initial_rgba: u32) -> Self {
        Self {
            current_rgba: initial_rgba,
            target_rgba: initial_rgba,
            from_rgba: initial_rgba,
            started_ms: None,
        }
    }

    pub(crate) fn retarget(&mut self, target_rgba: u32, now_ms: f32, reduced_motion: bool) {
        self.advance(now_ms, reduced_motion);
        if self.target_rgba == target_rgba {
            return;
        }
        self.target_rgba = target_rgba;
        if reduced_motion {
            self.current_rgba = target_rgba;
            self.from_rgba = target_rgba;
            self.started_ms = None;
        } else {
            self.from_rgba = self.current_rgba;
            self.started_ms = Some(now_ms);
        }
    }

    /// Returns `true` while an animation frame is still required.
    pub(crate) fn advance(&mut self, now_ms: f32, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.current_rgba = self.target_rgba;
            self.from_rgba = self.target_rgba;
            self.started_ms = None;
            return false;
        }
        let Some(started_ms) = self.started_ms else {
            return false;
        };
        let elapsed = (now_ms - started_ms).max(0.0);
        let progress = (elapsed / CATEGORY_COLOR_DURATION_MS).clamp(0.0, 1.0);
        self.current_rgba = lerp_rgba(self.from_rgba, self.target_rgba, progress);
        if progress >= 1.0 {
            self.current_rgba = self.target_rgba;
            self.from_rgba = self.target_rgba;
            self.started_ms = None;
            false
        } else {
            true
        }
    }
}

// ---------------------------------------------------------------------------
// Search filter & selection interface (reserved for #36 AppShell linkage)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CategorySearchEntry {
    pub(crate) category: SettingsCategory,
    pub(crate) searchable_text: String,
}

impl CategorySearchEntry {
    pub(crate) fn new(category: SettingsCategory, searchable_text: impl Into<String>) -> Self {
        Self {
            category,
            searchable_text: searchable_text.into(),
        }
    }
}

/// Mirrors `SettingsPage.qml:15-31`: splits `filter_text` on whitespace and
/// keeps categories whose combined text contains every token (case-insensitive).
pub(crate) fn matching_categories(
    filter_text: &str,
    entries: &[CategorySearchEntry],
) -> Vec<SettingsCategory> {
    let lower_filter = filter_text.trim().to_lowercase();
    let words: Vec<&str> = lower_filter.split_whitespace().collect();
    let mut result = Vec::new();
    for entry in entries {
        let haystack = entry.searchable_text.to_lowercase();
        if words.iter().all(|word| haystack.contains(word)) && !result.contains(&entry.category) {
            result.push(entry.category);
        }
    }
    result
}

/// Mirrors `SettingsPage.qml:32-36` (`selectMatchingCategory`).
pub(crate) fn resolve_selected_category(
    current: Option<SettingsCategory>,
    matching: &[SettingsCategory],
) -> Option<SettingsCategory> {
    if let Some(selected) = current
        && matching.contains(&selected)
    {
        return Some(selected);
    }
    matching.first().copied()
}

/// Splits matching categories into primary QML items and preserved Meliora
/// sections while preserving exact canonical order.
pub(crate) fn partition_categories(
    matching: &[SettingsCategory],
) -> (Vec<SettingsCategory>, Vec<SettingsCategory>) {
    let mut primary = Vec::new();
    let mut extra = Vec::new();
    for &cat in matching {
        if cat.is_qml_primary() {
            primary.push(cat);
        } else {
            extra.push(cat);
        }
    }
    (primary, extra)
}

// ---------------------------------------------------------------------------
// Full geometry model (`640×420`, `900×600`, `1400×900`, narrow scroll)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Rect {
    pub(crate) fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub(crate) fn right(self) -> f32 {
        self.x + self.width
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategoryItemSlot {
    pub(crate) category: SettingsCategory,
    pub(crate) rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsSidebarLayout {
    pub(crate) viewport_rect: Rect,
    pub(crate) title_rect: Rect,
    pub(crate) items: Vec<CategoryItemSlot>,
    pub(crate) extra_divider_rect: Option<Rect>,
    pub(crate) return_button_rect: Rect,
    pub(crate) content_height: f32,
    pub(crate) max_scroll: f32,
    pub(crate) needs_scroll: bool,
}

impl SettingsSidebarLayout {
    pub(crate) fn slot(&self, category: SettingsCategory) -> Option<&CategoryItemSlot> {
        self.items.iter().find(|item| item.category == category)
    }

    /// Computes a clamped scroll offset that keeps `category`'s slot fully
    /// visible inside the sidebar viewport without shifting already-visible rows.
    pub(crate) fn scroll_to_reveal(
        &self,
        category: SettingsCategory,
        current_scroll_y: f32,
    ) -> f32 {
        let clamped = current_scroll_y.clamp(0.0, self.max_scroll);
        let Some(slot) = self.slot(category) else {
            return clamped;
        };
        let view_h = self.viewport_rect.height.max(0.0);
        if slot.rect.y < clamped {
            slot.rect.y.clamp(0.0, self.max_scroll)
        } else if slot.rect.bottom() > clamped + view_h {
            (slot.rect.bottom() - view_h).clamp(0.0, self.max_scroll)
        } else {
            clamped
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SettingsBodyLayout {
    pub(crate) content_rect: Rect,
    pub(crate) body_pad_left: f32,
    pub(crate) body_pad_right: f32,
    pub(crate) body_pad_top: f32,
    pub(crate) body_bottom_pad: f32,
    pub(crate) body_width: f32,
    pub(crate) spacing: f32,
    pub(crate) stats_fits_heatmap_width: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsShellLayout {
    pub(crate) inner_width: f32,
    pub(crate) inner_height: f32,
    pub(crate) sidebar: SettingsSidebarLayout,
    pub(crate) body: SettingsBodyLayout,
}

pub(crate) fn compute_sidebar_layout(
    viewport_height: f32,
    matching: &[SettingsCategory],
) -> SettingsSidebarLayout {
    let inner_item_w = (CATEGORY_PANE_WIDTH - CATEGORY_PANE_PAD_X * 2.0).max(0.0);
    let mut y = CATEGORY_PANE_PAD_TOP;

    let title_height = CATEGORY_TITLE_LINE_HEIGHT + CATEGORY_TITLE_BOTTOM_PAD;
    let title_rect = Rect {
        x: CATEGORY_PANE_PAD_X,
        y,
        width: inner_item_w,
        height: title_height,
    };
    y += title_height;

    let (primary, extra) = partition_categories(matching);
    let mut items = Vec::with_capacity(primary.len() + extra.len());

    for category in &primary {
        y += CATEGORY_ITEM_SPACING;
        items.push(CategoryItemSlot {
            category: *category,
            rect: Rect {
                x: CATEGORY_PANE_PAD_X,
                y,
                width: inner_item_w,
                height: CATEGORY_ITEM_HEIGHT,
            },
        });
        y += CATEGORY_ITEM_HEIGHT;
    }

    let extra_divider_rect = if !primary.is_empty() && !extra.is_empty() {
        y += CATEGORY_ITEM_SPACING + CATEGORY_EXTRA_DIVIDER_MARGIN_Y;
        let rect = Rect {
            x: CATEGORY_PANE_PAD_X,
            y,
            width: inner_item_w,
            height: CATEGORY_EXTRA_DIVIDER_HEIGHT,
        };
        y += CATEGORY_EXTRA_DIVIDER_HEIGHT + CATEGORY_EXTRA_DIVIDER_MARGIN_Y;
        Some(rect)
    } else {
        None
    };

    for category in &extra {
        y += CATEGORY_ITEM_SPACING;
        items.push(CategoryItemSlot {
            category: *category,
            rect: Rect {
                x: CATEGORY_PANE_PAD_X,
                y,
                width: inner_item_w,
                height: CATEGORY_ITEM_HEIGHT,
            },
        });
        y += CATEGORY_ITEM_HEIGHT;
    }

    y += CATEGORY_PANE_PAD_BOTTOM;

    let viewport_h = viewport_height.max(0.0);
    let max_scroll = (y - viewport_h).max(0.0);

    SettingsSidebarLayout {
        viewport_rect: Rect {
            x: 0.0,
            y: 0.0,
            width: CATEGORY_PANE_WIDTH,
            height: viewport_h,
        },
        title_rect,
        items,
        extra_divider_rect,
        return_button_rect: Rect {
            x: CATEGORY_PANE_PAD_X,
            y,
            width: 0.0,
            height: 0.0,
        },
        content_height: y,
        max_scroll,
        needs_scroll: max_scroll > 0.0,
    }
}

pub(crate) fn compute_shell_layout(
    window_width: f32,
    window_height: f32,
    client_chrome: bool,
    matching: &[SettingsCategory],
    scrollbar_always_visible: bool,
) -> SettingsShellLayout {
    let shadow_inset = if client_chrome {
        WINDOW_CLIENT_SHADOW_SIZE * 2.0
    } else {
        0.0
    };
    let header_height = if client_chrome {
        WINDOW_HEADER_HEIGHT
    } else {
        0.0
    };
    let inner_width = (window_width - shadow_inset).max(0.0);
    let inner_height = (window_height - shadow_inset - header_height).max(0.0);

    let sidebar = compute_sidebar_layout(inner_height, matching);

    let content_width = (inner_width - CONTENT_X).max(0.0);
    let body_pad_right = BODY_PAD_X
        + if scrollbar_always_visible {
            SCROLLBAR_ALWAYS_VISIBLE_GUTTER
        } else {
            0.0
        };
    let body_width = (content_width - BODY_PAD_X - body_pad_right).max(0.0);

    SettingsShellLayout {
        inner_width,
        inner_height,
        sidebar,
        body: SettingsBodyLayout {
            content_rect: Rect {
                x: CONTENT_X,
                y: 0.0,
                width: content_width,
                height: inner_height,
            },
            body_pad_left: BODY_PAD_X,
            body_pad_right,
            body_pad_top: BODY_PAD_TOP,
            body_bottom_pad: BODY_BOTTOM_PAD,
            body_width,
            spacing: BODY_SPACING,
            stats_fits_heatmap_width: body_width >= STATS_HEATMAP_APPROX_WIDTH,
        },
    }
}

// ---------------------------------------------------------------------------
// Standalone unit tests (`rustc --edition=2024 --test -D warnings`)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries(include_kugou: bool) -> Vec<CategorySearchEntry> {
        SettingsCategory::visible_categories(include_kugou)
            .iter()
            .map(|&cat| {
                let text = match cat {
                    SettingsCategory::General => "基本 General 语言 启动 动画 减少动效",
                    SettingsCategory::Library => "资料库 Library 本地音乐目录 索引 扫描",
                    SettingsCategory::Playback => "播放 Playback 队列 音频输出 切歌",
                    SettingsCategory::Appearance => "外观 Appearance 主题 全宽 双栏 网格 滚动条",
                    SettingsCategory::Downloads => "下载 Downloads 文件 并发 歌词",
                    SettingsCategory::Sources => "音源 Sources 洛雪 JS SHA-256",
                    SettingsCategory::Accounts => "账号 Accounts 网易云 哔哩哔哩 Cookie",
                    SettingsCategory::Shortcuts => "快捷键 Shortcuts 全局 应用内",
                    SettingsCategory::Backup => "备份与恢复 Backup 导出 导入 重置",
                    SettingsCategory::Other => "其他 Other 托盘 窗口 列表位置 命令面板",
                    SettingsCategory::About => "关于 About 版本 诊断 许可",
                    SettingsCategory::Equalizer => "均衡器 Equalizer EQ 音频效果 频段",
                    SettingsCategory::Stats => "收听统计 Stats 热力图 排行",
                    SettingsCategory::Kugou => "酷狗音乐 KuGou 在线 扫码",
                };
                CategorySearchEntry::new(cat, text)
            })
            .collect()
    }

    #[test]
    fn preserves_exact_qml_category_order_and_metrics() {
        assert_eq!(CATEGORY_PANE_WIDTH, 156.0);
        assert_eq!(CATEGORY_PANE_PAD_X, 14.0);
        assert_eq!(CATEGORY_PANE_PAD_TOP, 22.0);
        assert_eq!(CATEGORY_ITEM_SPACING, 3.0);
        assert_eq!(CATEGORY_TITLE_FONT_SIZE, 27.0);
        assert_eq!(CATEGORY_TITLE_BOTTOM_PAD, 12.0);
        assert_eq!(CATEGORY_ITEM_HEIGHT, 34.0);
        assert_eq!(CATEGORY_ITEM_RADIUS, 9.0);
        assert_eq!(CATEGORY_ITEM_TEXT_LEFT, 13.0);
        assert_eq!(CATEGORY_ITEM_FONT_SIZE, 13.0);
        assert_eq!(CATEGORY_COLOR_DURATION_MS, 90.0);
        assert_eq!(CONTENT_X, 156.0);
        assert_eq!(BODY_PAD_X, 29.0);
        assert_eq!(BODY_PAD_TOP, 23.0);
        assert_eq!(BODY_SPACING, 13.0);
        assert_eq!(PAGE_TITLE_FONT_SIZE, 28.0);
        assert_eq!(PAGE_TITLE_LINE_HEIGHT, 34.0);
        assert_eq!(PAGE_DESC_FONT_SIZE, 12.0);
        assert_eq!(PAGE_DESC_LINE_HEIGHT, 17.0);
        assert_eq!(PAGE_DESC_BOTTOM_PAD, 4.0);
        assert_eq!(GROUP_CARD_RADIUS, 14.0);
        assert_eq!(GROUP_CARD_PAD, 16.0);
        assert_eq!(UNAVAILABLE_CARD_MIN_HEIGHT, 132.0);
        assert_eq!(UNAVAILABLE_CARD_PAD_X, 28.0);
        assert_eq!(UNAVAILABLE_CARD_PAD_Y, 20.0);
        assert_eq!(UNAVAILABLE_CARD_GAP, 8.0);
        assert_eq!(UNAVAILABLE_TITLE_FONT_SIZE, 15.0);
        assert_eq!(UNAVAILABLE_DESC_FONT_SIZE, 11.0);

        let cats = SettingsCategory::visible_categories(false);
        assert_eq!(
            cats,
            &[
                SettingsCategory::General,
                SettingsCategory::Library,
                SettingsCategory::Playback,
                SettingsCategory::Appearance,
                SettingsCategory::Downloads,
                SettingsCategory::Sources,
                SettingsCategory::Accounts,
                SettingsCategory::Shortcuts,
                SettingsCategory::Backup,
                SettingsCategory::Stats,
                SettingsCategory::Other,
                SettingsCategory::About,
            ]
        );
        assert_eq!(cats.len(), 12);
        let with_kugou = SettingsCategory::visible_categories(true);
        assert_eq!(with_kugou, cats);

        let mut ids = std::collections::HashSet::new();
        for cat in with_kugou {
            assert!(ids.insert(cat.element_id()));
        }
    }

    #[test]
    fn layout_across_canonical_viewports_and_narrow_scroll_reachability() {
        for include_kugou in [false, true] {
            let matching = SettingsCategory::visible_categories(include_kugou);

            // 640×420 (window_min_size): sidebar overflows, scrolling reaches last item.
            let min_layout = compute_shell_layout(640.0, 420.0, true, matching, false);
            assert_eq!(min_layout.inner_width, 620.0);
            assert_eq!(min_layout.inner_height, 363.0);
            assert_eq!(min_layout.body.content_rect.x, 156.0);
            assert_eq!(min_layout.body.content_rect.width, 464.0);
            assert_eq!(min_layout.body.body_width, 406.0);
            assert!(min_layout.sidebar.needs_scroll);
            assert!(min_layout.sidebar.extra_divider_rect.is_none());

            // 900×600 (default window size): verify exact body deduction (w - 58).
            let default_layout = compute_shell_layout(900.0, 600.0, true, matching, false);
            assert_eq!(default_layout.inner_width, 880.0);
            assert_eq!(default_layout.inner_height, 543.0);
            assert_eq!(default_layout.body.content_rect.width, 724.0);
            assert_eq!(default_layout.body.body_width, 666.0);
            assert!(default_layout.body.stats_fits_heatmap_width);
            assert!(!default_layout.sidebar.needs_scroll);

            // 900×600 without client shadow/header (pure QML coordinate check).
            let raw_default = compute_shell_layout(900.0, 600.0, false, matching, false);
            assert_eq!(raw_default.body.content_rect.width, 744.0);
            assert_eq!(raw_default.body.body_width, 686.0);
            assert!(raw_default.body.stats_fits_heatmap_width);

            // 900×600 with always_show_scrollbars reserves +10px on the right edge.
            let sb_layout = compute_shell_layout(900.0, 600.0, true, matching, true);
            assert_eq!(sb_layout.body.body_pad_right, 39.0);
            assert_eq!(sb_layout.body.body_width, 656.0);

            // 1400×900: all categories fit with zero sidebar scrolling.
            let wide_layout = compute_shell_layout(1400.0, 900.0, true, matching, false);
            assert_eq!(wide_layout.inner_width, 1380.0);
            assert_eq!(wide_layout.inner_height, 843.0);
            assert_eq!(wide_layout.body.body_width, 1166.0);
            assert!(wide_layout.body.stats_fits_heatmap_width);
            assert!(!wide_layout.sidebar.needs_scroll);
            assert_eq!(wide_layout.sidebar.max_scroll, 0.0);

            // Verify non-overlapping strictly monotonic vertical slots and full reachability.
            for layout in [&min_layout, &default_layout, &wide_layout] {
                let items = &layout.sidebar.items;
                assert_eq!(items.len(), matching.len());
                assert!(items[0].rect.y >= layout.sidebar.title_rect.bottom());
                for pair in items.windows(2) {
                    assert!(pair[1].rect.y >= pair[0].rect.bottom() + CATEGORY_ITEM_SPACING);
                    assert_eq!(pair[0].rect.width, CATEGORY_PANE_WIDTH - CATEGORY_PANE_PAD_X * 2.0);
                    assert_eq!(
                        pair[0].rect.right(),
                        CATEGORY_PANE_WIDTH - CATEGORY_PANE_PAD_X
                    );
                    assert_eq!(pair[0].rect.height, 34.0);
                }
                let last_item = items.last().unwrap();
                assert!(
                    last_item.rect.bottom() + CATEGORY_PANE_PAD_BOTTOM
                        <= layout.sidebar.content_height + 0.01
                );

                // Scrolling to `max_scroll` must expose the last category cleanly.
                let scroll_end = layout.sidebar.max_scroll;
                let view_bottom = scroll_end + layout.sidebar.viewport_rect.height;
                assert!(last_item.rect.y >= scroll_end);
                assert!(last_item.rect.bottom() <= view_bottom + 0.01);
            }
        }

        // Empty filter still keeps title cleanly without scroll overflow.
        let empty = compute_shell_layout(640.0, 420.0, true, &[], false);
        assert!(empty.sidebar.items.is_empty());
        assert!(empty.sidebar.extra_divider_rect.is_none());
        assert!(!empty.sidebar.needs_scroll);
        assert_eq!(empty.sidebar.max_scroll, 0.0);

        // Ultra-short viewport stays non-negative and lets max_scroll reach the last category.
        let short = compute_shell_layout(
            640.0,
            200.0,
            true,
            SettingsCategory::visible_categories(true),
            false,
        );
        assert!(short.sidebar.needs_scroll);
        assert!(
            short.sidebar.items.last().unwrap().rect.bottom()
                <= short.sidebar.max_scroll + short.sidebar.viewport_rect.height + 0.01
        );
    }

    #[test]
    fn sidebar_scroll_to_reveal_keeps_visible_rows_stable_and_reveals_hidden_rows() {
        let cats = SettingsCategory::visible_categories(true);
        let sidebar = compute_sidebar_layout(363.0, cats); // 640×420 client height

        // Top item already visible at scroll 0 -> stay at 0.
        assert_eq!(
            sidebar.scroll_to_reveal(SettingsCategory::General, 0.0),
            0.0
        );
        // Bottom-most item (KuGou) is hidden at scroll 0 -> scroll down precisely to reveal bottom.
        let kugou_rect = sidebar.slot(SettingsCategory::About).unwrap().rect;
        let reveal_kugou = sidebar.scroll_to_reveal(SettingsCategory::About, 0.0);
        assert!(reveal_kugou > 0.0);
        assert!(reveal_kugou <= kugou_rect.y);
        assert!((reveal_kugou + 363.0 - kugou_rect.bottom()).abs() < 0.01);

        // Once scrolled down, revealing General scrolls straight back up to General.y.
        let general_rect = sidebar.slot(SettingsCategory::General).unwrap().rect;
        assert_eq!(
            sidebar.scroll_to_reveal(SettingsCategory::General, reveal_kugou),
            general_rect.y
        );
    }

    #[test]
    fn filter_matching_and_selection_follow_qml_rules() {
        let entries = sample_entries(true);

        // Empty / whitespace filter keeps every category.
        assert_eq!(matching_categories("   ", &entries).len(), 12);

        // Multi-token case-insensitive AND match.
        let eq_matches = matching_categories("eq 频段", &entries);
        assert!(eq_matches.is_empty());

        let stats_matches = matching_categories("统计 热力图", &entries);
        assert_eq!(stats_matches, vec![SettingsCategory::Stats]);

        let source_matches = matching_categories("sha-256 洛雪", &entries);
        assert_eq!(source_matches, vec![SettingsCategory::Sources]);

        // Keeps current selection if it still matches, else falls back to first match.
        assert_eq!(
            resolve_selected_category(
                Some(SettingsCategory::Sources),
                &[SettingsCategory::General, SettingsCategory::Sources]
            ),
            Some(SettingsCategory::Sources)
        );
        assert_eq!(
            resolve_selected_category(
                Some(SettingsCategory::About),
                &[SettingsCategory::Playback, SettingsCategory::Equalizer]
            ),
            Some(SettingsCategory::Playback)
        );
        assert_eq!(
            resolve_selected_category(Some(SettingsCategory::General), &[]),
            None
        );

        // Divider disappears when either side is empty.
        let only_extra = compute_sidebar_layout(600.0, &[SettingsCategory::Equalizer]);
        assert!(only_extra.extra_divider_rect.is_none());
        let only_primary = compute_sidebar_layout(600.0, &[SettingsCategory::General]);
        assert!(only_primary.extra_divider_rect.is_none());
    }

    #[test]
    fn color_motion_interpolates_linearly_over_90ms_and_honors_reduced_motion() {
        let light = SettingsShellPalette::for_theme(false);
        let dark = SettingsShellPalette::for_theme(true);
        let light_over_dark = SettingsShellPalette::for_theme_and_canvas(false, true);
        assert!(!light_over_dark.is_dark && light_over_dark.canvas_dark);
        assert_eq!(light_over_dark.canvas_text_rgb, 0xF9_FB_FF);
        assert_eq!(light_over_dark.card_text_rgb, 0x16_1D_26);
        assert_eq!(light_over_dark.card_panel_rgba, 0xFF_FF_FF_CC);

        // Explicit Qt #AARRGGBB -> GPUI 0xRRGGBBAA verification.
        assert_eq!(light.panel_rgba, 0xFF_FF_FF_AD);
        assert_eq!(dark.panel_rgba, 0x24_2C_35_98);
        assert_eq!(light.canvas_selected_rgba, 0xFF_FF_FF_50);
        assert_eq!(dark.canvas_selected_rgba, 0xFF_FF_FF_28);
        assert_eq!(light.canvas_hover_rgba, 0xFF_FF_FF_24);
        assert_eq!(dark.canvas_hover_rgba, 0xFF_FF_FF_12);

        // Fade from transparent to white hover must preserve pure white RGB (no gray flash).
        let mid = lerp_rgba(0x00_00_00_00, 0xFF_FF_FF_50, 0.5);
        assert_eq!(mid & 0xFF_FF_FF_00, 0xFF_FF_FF_00);
        assert_eq!(mid & 0xFF, 0x28);

        let idle = light.category_bg_rgba(false, false);
        let hover = light.category_bg_rgba(false, true);
        let selected = light.category_bg_rgba(true, false);

        let mut motion = CategoryColorMotion::new(idle);
        motion.retarget(selected, 100.0, false);
        assert!(motion.advance(145.0, false));
        assert_eq!(motion.current_rgba & 0xFF, 0x28);

        // Mid-flight reversal starts smoothly from current animated color.
        motion.retarget(hover, 145.0, false);
        assert_eq!(motion.from_rgba & 0xFF, 0x28);
        assert!(!motion.advance(235.0, false));
        assert_eq!(motion.current_rgba, hover);

        // Reduced motion snaps immediately with zero extra frames.
        motion.retarget(selected, 300.0, true);
        assert_eq!(motion.current_rgba, selected);
        assert!(motion.started_ms.is_none());
        assert!(!motion.advance(301.0, true));
    }

    #[test]
    fn lifecycle_and_frame_index_invariants_hold() {
        assert!(!SettingsCategory::Equalizer.cacheable());
        assert!(SettingsCategory::Equalizer.fills_height());

        assert_eq!(SettingsCategory::Downloads.is_unavailable(),!cfg!(feature="online_sources"));
        assert_eq!(SettingsCategory::Downloads.cacheable(),cfg!(feature="online_sources"));
        assert!(!SettingsCategory::Downloads.fills_height());
        assert_eq!(SettingsCategory::Accounts.is_unavailable(),!cfg!(feature="online_sources"));
        assert!(!SettingsCategory::Accounts.cacheable());
        assert!(!SettingsCategory::Accounts.fills_height());

        assert!(!SettingsCategory::Backup.is_unavailable());
        assert!(!SettingsCategory::Backup.cacheable());
        assert!(!SettingsCategory::Shortcuts.is_unavailable());
        assert!(!SettingsCategory::Shortcuts.cacheable());
        for cat in SettingsCategory::visible_categories(true) {
            let idx = cat.frame_index();
            assert_eq!(SettingsCategory::from_frame_index(idx), Some(*cat));
            assert_eq!(frame_label_for_index(idx), cat.stable_id());
        }
        assert_eq!(frame_label_for_index(EMPTY_FRAME_INDEX), "empty");
        assert_eq!(frame_label_for_index(200), "closed");
        // Verify legacy IDs/indices remain untouched for `[frame] section=`.
        assert_eq!(frame_label_for_index(0), "interface");
        assert_eq!(frame_label_for_index(1), "library");
        assert_eq!(frame_label_for_index(2), "playback");
        assert_eq!(frame_label_for_index(3), "equalizer");
        assert_eq!(frame_label_for_index(4), "stats");
        assert_eq!(frame_label_for_index(5), "kugou");
        assert_eq!(frame_label_for_index(6), "about");
        assert_eq!(frame_label_for_index(7), "sources");
    }
}
