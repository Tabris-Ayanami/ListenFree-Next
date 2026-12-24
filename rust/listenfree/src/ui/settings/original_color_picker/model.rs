//! Device-independent color math, validation, palette generation, and controlled
//! state machine for ListenFree's original `ColorPickerPopup.qml`.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/components/ColorPickerPopup.qml` (lines 1-173)
//! - `music_player_desktop/pages/SettingsPage.qml` (lines 336-339, 356, 852)
//! - `music_player_desktop/components/AppTheme.qml` (lines 38-39, 99, 106-111)
//! - `music_player_desktop/translations/en_US.json` (lines 36, 274, 408, 411,
//!   433, 437, 522)
//!
//! Zero GPUI or external crate dependencies so this module compiles and runs
//! standalone under `rustc --edition=2024 --test -D warnings`.

/// Default color passed by `ColorPickerPopup.qml:9` and `SettingsPage.qml:356`.
pub const DEFAULT_COLOR_HEX: &str = "#c8bad9";

/// Palette dimensions (`ColorPickerPopup.qml:64-73`).
pub const PALETTE_COLUMNS: usize = 12;
pub const PALETTE_ROWS: usize = 10;
pub const PALETTE_COUNT: usize = PALETTE_COLUMNS * PALETTE_ROWS;

/// Exact RGB Manhattan-distance selection threshold (`ColorPickerPopup.qml:83`).
pub const SELECTION_DISTANCE_THRESHOLD: f64 = 0.015;

/// Strict HEX input constraint (`ColorPickerPopup.qml:98-99`).
pub const HEX_MAX_LEN: usize = 7;

/// Channel numeric bounds (`ColorPickerPopup.qml:115, 130`).
pub const RGB_MIN: u8 = 0;
pub const RGB_MAX: u8 = 255;

/// Opacity percentage slider bounds (`ColorPickerPopup.qml:140`).
pub const OPACITY_MIN: u8 = 0;
pub const OPACITY_MAX: u8 = 100;

/// Number of favorite quick swatches (`ColorPickerPopup.qml:157`).
pub const FAVORITE_COUNT: usize = 7;

/// Exact `AppTheme.accent` values (`AppTheme.qml:99`).
pub const ACCENT_DARK: ColorRgba = ColorRgba::rgb(0xB5, 0xBD, 0xC5);
pub const ACCENT_LIGHT: ColorRgba = ColorRgba::rgb(0x58, 0x63, 0x6D);

/// Exact `AppTheme.normalWindowCornerRadius` (`AppTheme.qml:35-39`: `18 + 14`).
pub const DEFAULT_OVERLAY_CORNER_RADIUS: f32 = 32.0;

/// Default selected color (`#c8bad9`, opaque).
pub const DEFAULT_COLOR: ColorRgba = ColorRgba::rgb(0xC8, 0xBA, 0xD9);

/// Exact bilingual copy from `ColorPickerPopup.qml` and `translations/en_US.json`.
pub const TEXT_TITLE_ZH: &str = "颜色";
pub const TEXT_TITLE_EN: &str = "Color";
pub const TEXT_TAB_PALETTE_ZH: &str = "色板";
pub const TEXT_TAB_PALETTE_EN: &str = "Palette";
pub const TEXT_TAB_VALUE_ZH: &str = "数值";
pub const TEXT_TAB_VALUE_EN: &str = "Value";
pub const TEXT_HEX_LABEL: &str = "HEX";
pub const TEXT_CHANNELS_ZH: [&str; 3] = ["红", "绿", "蓝"];
pub const TEXT_CHANNELS_EN: [&str; 3] = ["Red", "Green", "Blue"];
pub const TEXT_OPACITY_ZH: &str = "不透明度";
pub const TEXT_OPACITY_EN: &str = "Opacity";
pub const TEXT_CLOSE_ZH: &str = "关闭";
pub const TEXT_CLOSE_EN: &str = "Close";

/// Canonical 8-bit sRGBA color exchanged between the host and the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for ColorRgba {
    fn default() -> Self {
        DEFAULT_COLOR
    }
}

impl ColorRgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Converts unit floats `[0.0, 1.0]` into 8-bit RGBA with half-away-from-zero
    /// rounding (`Math.round(v * 255)` in QML). Non-finite values clamp to `0`.
    pub fn from_unit_f64(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self {
            r: unit_to_u8(r),
            g: unit_to_u8(g),
            b: unit_to_u8(b),
            a: unit_to_u8(a),
        }
    }

    /// Converts to unit floats `[0.0, 1.0]`.
    pub fn to_unit_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
            f64::from(self.a) / 255.0,
        )
    }

    /// Replaces RGB while preserving the exact existing alpha byte.
    pub const fn with_rgb(self, r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: self.a }
    }

    /// Replaces a single RGB channel while preserving the other channels and alpha.
    pub const fn with_channel(self, channel: RgbChannel, value: u8) -> Self {
        match channel {
            RgbChannel::Red => Self { r: value, ..self },
            RgbChannel::Green => Self { g: value, ..self },
            RgbChannel::Blue => Self { b: value, ..self },
        }
    }

    /// Reads an RGB channel value in `0..=255`.
    pub const fn channel(self, channel: RgbChannel) -> u8 {
        match channel {
            RgbChannel::Red => self.r,
            RgbChannel::Green => self.g,
            RgbChannel::Blue => self.b,
        }
    }

    /// Returns the displayed integer opacity percentage (`0..=100`, matching
    /// `Math.round(popup.selectedColor.a * 100)` at `ColorPickerPopup.qml:140,152`).
    pub fn alpha_percent(self) -> u8 {
        ((f64::from(self.a) / 255.0) * 100.0)
            .round()
            .clamp(f64::from(OPACITY_MIN), f64::from(OPACITY_MAX)) as u8
    }

    /// Replaces alpha from an integer opacity percentage in `0..=100`
    /// (`value / 100` at `ColorPickerPopup.qml:141`).
    pub fn with_alpha_percent(self, percent: u8) -> Self {
        let clamped = percent.min(OPACITY_MAX);
        Self {
            a: unit_to_u8(f64::from(clamped) / 100.0),
            ..self
        }
    }

    /// Formats uppercase `#RRGGBB` matching `popup.hex()` (`ColorPickerPopup.qml:24-26`).
    pub fn to_hex_rgb(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Formats lowercase `#rrggbb` (when opaque) or `#aarrggbb` (when translucent),
    /// matching Qt's `String(color)` serialization (`SettingsPage.qml:338`).
    pub fn to_qt_string(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.a, self.r, self.g, self.b)
        }
    }

    /// Packed `0x00RRGGBB` integer for `gpui::rgb(...)`.
    pub const fn to_gpui_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Packed `0xRRGGBBAA` integer for `gpui::rgba(...)`.
    pub const fn to_gpui_rgba_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | (self.a as u32)
    }

    /// Strictly parses `#RRGGBB` matching QML `RegularExpressionValidator { /#[0-9a-fA-F]{6}/ }`
    /// with full-string matching (`ColorPickerPopup.qml:99`).
    pub fn parse_hex_rgb(input: &str) -> Option<(u8, u8, u8)> {
        let bytes = input.as_bytes();
        if bytes.len() != HEX_MAX_LEN || bytes[0] != b'#' {
            return None;
        }
        let r = parse_hex_byte(bytes[1], bytes[2])?;
        let g = parse_hex_byte(bytes[3], bytes[4])?;
        let b = parse_hex_byte(bytes[5], bytes[6])?;
        Some((r, g, b))
    }

    /// Strictly parses a host Qt color string (`#RRGGBB` or `#AARRGGBB`).
    pub fn parse_qt_color(input: &str) -> Option<Self> {
        let bytes = input.as_bytes();
        if bytes.first() != Some(&b'#') {
            return None;
        }
        match bytes.len() {
            7 => {
                let r = parse_hex_byte(bytes[1], bytes[2])?;
                let g = parse_hex_byte(bytes[3], bytes[4])?;
                let b = parse_hex_byte(bytes[5], bytes[6])?;
                Some(Self::rgb(r, g, b))
            }
            9 => {
                let a = parse_hex_byte(bytes[1], bytes[2])?;
                let r = parse_hex_byte(bytes[3], bytes[4])?;
                let g = parse_hex_byte(bytes[5], bytes[6])?;
                let b = parse_hex_byte(bytes[7], bytes[8])?;
                Some(Self::new(r, g, b, a))
            }
            _ => None,
        }
    }
}

fn unit_to_u8(v: f64) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn parse_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((parse_hex_nibble(hi)? << 4) | parse_hex_nibble(lo)?)
}

/// Strictly parses an RGB numeric field (`IntValidator { bottom: 0; top: 255 }`,
/// `ColorPickerPopup.qml:128`): only ASCII digits, length 1..=3, numeric value 0..=255.
pub fn parse_rgb_channel(input: &str) -> Option<u8> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || bytes.len() > 3 || !bytes.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: u16 = input.parse().ok()?;
    (value <= u16::from(RGB_MAX)).then_some(value as u8)
}

/// Popup tab index (`ColorPickerPopup.qml:10, 48`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ColorPickerTab {
    #[default]
    Palette = 0,
    Value = 1,
}

impl ColorPickerTab {
    pub const ALL: [Self; 2] = [Self::Palette, Self::Value];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Palette),
            1 => Some(Self::Value),
            _ => None,
        }
    }

    pub const fn label(self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Palette, true) => TEXT_TAB_PALETTE_ZH,
            (Self::Palette, false) => TEXT_TAB_PALETTE_EN,
            (Self::Value, true) => TEXT_TAB_VALUE_ZH,
            (Self::Value, false) => TEXT_TAB_VALUE_EN,
        }
    }
}

/// RGB channel index (`ColorPickerPopup.qml:106`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RgbChannel {
    Red = 0,
    Green = 1,
    Blue = 2,
}

impl RgbChannel {
    pub const ALL: [Self; 3] = [Self::Red, Self::Green, Self::Blue];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Red),
            1 => Some(Self::Green),
            2 => Some(Self::Blue),
            _ => None,
        }
    }

    pub const fn label(self, chinese: bool) -> &'static str {
        if chinese {
            TEXT_CHANNELS_ZH[self.index()]
        } else {
            TEXT_CHANNELS_EN[self.index()]
        }
    }
}

/// Target of a pointer drag or keyboard step inside the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliderTarget {
    Channel(RgbChannel),
    Alpha,
}

impl SliderTarget {
    pub const fn max_value(self) -> u8 {
        match self {
            Self::Channel(_) => RGB_MAX,
            Self::Alpha => OPACITY_MAX,
        }
    }
}

/// Editable text field inside the Value tab (`ColorPickerPopup.qml:93-134`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextFieldSlot {
    Hex,
    Rgb(RgbChannel),
}

impl TextFieldSlot {
    pub const ALL: [Self; 4] = [
        Self::Hex,
        Self::Rgb(RgbChannel::Red),
        Self::Rgb(RgbChannel::Green),
        Self::Rgb(RgbChannel::Blue),
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Hex => 0,
            Self::Rgb(ch) => 1 + ch.index(),
        }
    }
}

/// Exact HSL-to-sRGB conversion matching Qt's `Qt.hsla(h, s, l, 1)` (`QColor::fromHslF`).
///
/// NOTE: Strictly **HSL** (hue, saturation, lightness), NOT HSV.
pub fn hsla_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let s = if s.is_finite() {
        s.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let l = if l.is_finite() {
        l.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if s == 0.0 {
        return (l, l, l);
    }
    let h = if h.is_finite() {
        h.rem_euclid(1.0)
    } else {
        0.0
    };
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_rgb = |mut t: f64| -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (
        hue_to_rgb(h + 1.0 / 3.0).clamp(0.0, 1.0),
        hue_to_rgb(h).clamp(0.0, 1.0),
        hue_to_rgb(h - 1.0 / 3.0).clamp(0.0, 1.0),
    )
}

/// One cell of the 12×10 swatch palette (`ColorPickerPopup.qml:18-23`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaletteSwatch {
    pub index: usize,
    pub row: usize,
    pub col: usize,
    /// Exact float sRGB channels produced by the QML formula.
    pub r: f64,
    pub g: f64,
    pub b: f64,
    /// Canonical 8-bit RGB equivalent (opaque).
    pub color: ColorRgba,
}

/// Computes the exact swatch at `index` in `0..120` using the verbatim formula
/// from `ColorPickerPopup.qml:18-23`:
/// ```qml
/// const row = Math.floor(index / 12), col = index % 12
/// if (row === 0) return Qt.rgba(1 - col / 11, 1 - col / 11, 1 - col / 11, 1)
/// return Qt.hsla(((205 + col * 30) % 360) / 360,
///                row < 6 ? .82 : .86 - (row - 6) * .13,
///                row < 6 ? .12 + row * .072 : .60 + (row - 6) * .085, 1)
/// ```
pub fn palette_swatch(index: usize) -> Option<PaletteSwatch> {
    if index >= PALETTE_COUNT {
        return None;
    }
    let row = index / PALETTE_COLUMNS;
    let col = index % PALETTE_COLUMNS;
    let (r, g, b) = if row == 0 {
        let v = 1.0 - (col as f64) / 11.0;
        (v, v, v)
    } else {
        let h = ((205 + col * 30) % 360) as f64 / 360.0;
        let s = if row < 6 {
            0.82
        } else {
            0.86 - ((row - 6) as f64) * 0.13
        };
        let l = if row < 6 {
            0.12 + (row as f64) * 0.072
        } else {
            0.60 + ((row - 6) as f64) * 0.085
        };
        hsla_to_rgb(h, s, l)
    };
    Some(PaletteSwatch {
        index,
        row,
        col,
        r,
        g,
        b,
        color: ColorRgba::from_unit_f64(r, g, b, 1.0),
    })
}

/// Returns all 120 palette swatches in row-major order.
pub fn palette_swatches() -> [PaletteSwatch; PALETTE_COUNT] {
    std::array::from_fn(|index| palette_swatch(index).expect("index < PALETTE_COUNT"))
}

/// Returns whether `swatch` shows the white selection border for `selected`,
/// matching `ColorPickerPopup.qml:83` (`|Δr| + |Δg| + |Δb| < 0.015`, ignoring alpha).
pub fn is_swatch_selected(swatch: &PaletteSwatch, selected: ColorRgba) -> bool {
    let (sr, sg, sb, _) = selected.to_unit_f64();
    (swatch.r - sr).abs() + (swatch.g - sg).abs() + (swatch.b - sb).abs()
        < SELECTION_DISTANCE_THRESHOLD
}

/// Returns the accessible label matching `Accessible.name: String(value)` (`#rrggbb`).
pub fn swatch_accessible_name(index: usize) -> Option<String> {
    palette_swatch(index).map(|swatch| swatch.color.to_qt_string())
}

/// Exact seven favorite quick swatches (`ColorPickerPopup.qml:157`):
/// `["#c8bad9", "#33c759", "#ffcc00", "#ff8a25", "#ff4050", AppTheme.accent, "#7555ed"]`.
pub const fn favorite_colors(dark_mode: bool) -> [ColorRgba; FAVORITE_COUNT] {
    let accent = if dark_mode { ACCENT_DARK } else { ACCENT_LIGHT };
    [
        ColorRgba::rgb(0xC8, 0xBA, 0xD9),
        ColorRgba::rgb(0x33, 0xC7, 0x59),
        ColorRgba::rgb(0xFF, 0xCC, 0x00),
        ColorRgba::rgb(0xFF, 0x8A, 0x25),
        ColorRgba::rgb(0xFF, 0x40, 0x50),
        accent,
        ColorRgba::rgb(0x75, 0x55, 0xED),
    ]
}

/// Clamped keyboard navigation inside the 12×10 swatch grid.
pub fn move_swatch_focus(from: usize, dcol: isize, drow: isize) -> usize {
    let clamped = from.min(PALETTE_COUNT - 1);
    let row = (clamped / PALETTE_COLUMNS) as isize;
    let col = (clamped % PALETTE_COLUMNS) as isize;
    let next_row = (row + drow).clamp(0, (PALETTE_ROWS - 1) as isize) as usize;
    let next_col = (col + dcol).clamp(0, (PALETTE_COLUMNS - 1) as isize) as usize;
    next_row * PALETTE_COLUMNS + next_col
}

/// Host-injected state for the controlled `OriginalColorPicker`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPickerSnapshot {
    pub open: bool,
    pub selected_color: ColorRgba,
    pub dark_mode: bool,
    pub chinese: bool,
    pub reduced_motion: bool,
    pub motion_style_bright: bool,
    /// Modal overlay corner radius matching `AppTheme.windowCornerRadius`
    /// (`32.0` normal window, `0.0` when maximized).
    pub overlay_corner_radius: f32,
}

impl Default for ColorPickerSnapshot {
    fn default() -> Self {
        Self {
            open: false,
            selected_color: DEFAULT_COLOR,
            dark_mode: false,
            chinese: true,
            reduced_motion: false,
            motion_style_bright: false,
            overlay_corner_radius: DEFAULT_OVERLAY_CORNER_RADIUS,
        }
    }
}

/// Explicit intents emitted by the controlled color picker to its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorPickerIntent {
    /// Emitted immediately on swatch/favorite click, slider drag, or valid HEX/RGB commit.
    ColorEdited(ColorRgba),
    /// Emitted on close button click, Escape, or click outside the popup card.
    Close,
}

/// Result of committing a HEX or RGB text draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextCommitOutcome {
    pub intent: Option<ColorPickerIntent>,
    /// Set when invalid input was rejected immediately and the input must revert.
    pub reverted_to: Option<String>,
}

/// Ordered batch returned when flushing pending text drafts before a focus-stealing action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlushBatch {
    /// Intents in exact causal order (draft commits first, then the triggering action).
    pub intents: Vec<ColorPickerIntent>,
    /// Per-slot commit outcomes for inputs whose text reverted or normalized.
    pub outcomes: Vec<(TextFieldSlot, TextCommitOutcome)>,
    /// Flushed slots that emitted `ColorEdited` together with their post-commit revision,
    /// so the UI can revert only unmodified slots if the host rejects the edit.
    pub post_commit_reverts: Vec<(TextFieldSlot, u64)>,
}

/// Controlled state machine backing `OriginalColorPicker`.
///
/// `snapshot.selected_color` is NEVER mutated directly by user interactions; it
/// only changes when the host confirms via [`Self::sync_snapshot`].
#[derive(Clone, Debug)]
pub struct ColorPickerState {
    snapshot: ColorPickerSnapshot,
    current_tab: ColorPickerTab,
    hex_draft: String,
    hex_invalid: bool,
    rgb_drafts: [String; 3],
    rgb_invalid: [bool; 3],
    text_dirty: [bool; 4],
    dirty_order: Vec<TextFieldSlot>,
    draft_revisions: [u64; 4],
    active_drag: Option<SliderTarget>,
    /// Tracks the last value emitted during a single active pointer drag so
    /// dragging across multiple pixels inside the same integer step (or while
    /// the host rejects a value and re-syncs the unchanged snapshot) does not
    /// spam duplicate intents. Cleared on pointer release, open/close, or when
    /// the host confirms that exact color.
    active_drag_last: Option<ColorRgba>,
    /// Temporary base color seeded when a valid text draft is flushed right as
    /// a slider drag starts, so follow-up moves before host sync do not clobber
    /// the flushed draft. Cleared on release, tab switch, close, or color change.
    active_drag_base: Option<ColorRgba>,
    close_hovered: bool,
    close_pressed: bool,
    focused_swatch: Option<usize>,
    focused_favorite: Option<usize>,
}

impl ColorPickerState {
    pub fn new(snapshot: ColorPickerSnapshot) -> Self {
        let color = snapshot.selected_color;
        Self {
            snapshot: sanitize_snapshot(snapshot),
            current_tab: ColorPickerTab::Palette,
            hex_draft: color.to_hex_rgb(),
            hex_invalid: false,
            rgb_drafts: rgb_drafts_for(color),
            rgb_invalid: [false; 3],
            text_dirty: [false; 4],
            dirty_order: Vec::with_capacity(4),
            draft_revisions: [0; 4],
            active_drag: None,
            active_drag_last: None,
            active_drag_base: None,
            close_hovered: false,
            close_pressed: false,
            focused_swatch: None,
            focused_favorite: None,
        }
    }

    pub const fn snapshot(&self) -> &ColorPickerSnapshot {
        &self.snapshot
    }

    pub const fn is_open(&self) -> bool {
        self.snapshot.open
    }

    pub const fn selected_color(&self) -> ColorRgba {
        self.snapshot.selected_color
    }

    pub const fn current_tab(&self) -> ColorPickerTab {
        self.current_tab
    }

    pub fn hex_draft(&self) -> &str {
        &self.hex_draft
    }

    pub const fn hex_invalid(&self) -> bool {
        self.hex_invalid
    }

    pub fn rgb_draft(&self, channel: RgbChannel) -> &str {
        &self.rgb_drafts[channel.index()]
    }

    pub const fn rgb_invalid(&self, channel: RgbChannel) -> bool {
        self.rgb_invalid[channel.index()]
    }

    pub const fn is_slot_dirty(&self, slot: TextFieldSlot) -> bool {
        self.text_dirty[slot.index()]
    }

    pub fn has_dirty_draft(&self) -> bool {
        !self.dirty_order.is_empty()
    }

    pub const fn slot_revision(&self, slot: TextFieldSlot) -> u64 {
        self.draft_revisions[slot.index()]
    }

    pub const fn active_drag(&self) -> Option<SliderTarget> {
        self.active_drag
    }

    pub const fn close_hovered(&self) -> bool {
        self.close_hovered
    }

    pub const fn close_pressed(&self) -> bool {
        self.close_pressed
    }

    pub const fn focused_swatch(&self) -> Option<usize> {
        self.focused_swatch
    }

    pub const fn focused_favorite(&self) -> Option<usize> {
        self.focused_favorite
    }

    /// Applies a host-confirmed snapshot update. Returns `true` if any visible
    /// field changed.
    pub fn sync_snapshot(&mut self, raw_next: ColorPickerSnapshot) -> bool {
        let next = sanitize_snapshot(raw_next);
        let prev = self.snapshot;
        let changed = next != prev;
        let opening = !prev.open && next.open;
        let closing = prev.open && !next.open;
        let color_changed = prev.selected_color != next.selected_color;
        self.snapshot = next;

        if opening || closing {
            self.active_drag = None;
            self.active_drag_last = None;
            self.active_drag_base = None;
        } else if color_changed {
            self.active_drag_base = None;
            if self.active_drag_last == Some(next.selected_color) {
                self.active_drag_last = None;
            }
        }

        if opening || color_changed {
            self.revert_text_drafts();
        }
        if closing {
            self.close_hovered = false;
            self.close_pressed = false;
            self.focused_swatch = None;
            self.focused_favorite = None;
            self.revert_text_drafts();
        }
        changed
    }

    /// Reverts all text drafts to the current host-confirmed color.
    pub fn revert_text_drafts(&mut self) {
        let color = self.snapshot.selected_color;
        self.hex_draft = color.to_hex_rgb();
        self.hex_invalid = false;
        self.rgb_drafts = rgb_drafts_for(color);
        self.rgb_invalid = [false; 3];
        self.text_dirty = [false; 4];
        self.dirty_order.clear();
        for rev in &mut self.draft_revisions {
            *rev = rev.wrapping_add(1);
        }
    }

    /// Reverts a single text slot to the current host-confirmed color only if
    /// its revision still matches `expected_rev` (protecting newer user edits
    /// and host-confirmed updates).
    pub fn revert_slot_if_revision(
        &mut self,
        slot: TextFieldSlot,
        expected_rev: u64,
    ) -> Option<String> {
        let idx = slot.index();
        if self.draft_revisions[idx] != expected_rev {
            return None;
        }
        self.clear_slot_dirty(slot);
        let text = match slot {
            TextFieldSlot::Hex => {
                let value = self.snapshot.selected_color.to_hex_rgb();
                self.hex_draft = value.clone();
                self.hex_invalid = false;
                value
            }
            TextFieldSlot::Rgb(ch) => {
                let value = self.snapshot.selected_color.channel(ch).to_string();
                self.rgb_drafts[ch.index()] = value.clone();
                self.rgb_invalid[ch.index()] = false;
                value
            }
        };
        Some(text)
    }

    pub fn set_tab(&mut self, tab: ColorPickerTab) -> bool {
        if self.current_tab == tab {
            return false;
        }
        self.current_tab = tab;
        self.active_drag = None;
        self.active_drag_last = None;
        self.active_drag_base = None;
        true
    }

    /// Switches tab while flushing any dirty HEX/RGB drafts first (`onEditingFinished`),
    /// preserving valid user edits in strict causal order.
    pub fn set_tab_with_flush(&mut self, tab: ColorPickerTab) -> (bool, FlushBatch) {
        if self.current_tab == tab {
            return (false, FlushBatch::default());
        }
        let batch = self.flush_pending_drafts();
        self.set_tab(tab);
        (true, batch)
    }

    pub fn toggle_tab(&mut self) -> bool {
        let next = match self.current_tab {
            ColorPickerTab::Palette => ColorPickerTab::Value,
            ColorPickerTab::Value => ColorPickerTab::Palette,
        };
        self.set_tab(next)
    }

    pub fn set_close_hovered(&mut self, hovered: bool) -> bool {
        if self.close_hovered == hovered {
            return false;
        }
        self.close_hovered = hovered;
        if !hovered {
            self.close_pressed = false;
        }
        true
    }

    pub fn set_close_pressed(&mut self, pressed: bool) -> bool {
        if self.close_pressed == pressed {
            return false;
        }
        self.close_pressed = pressed;
        true
    }

    pub fn set_focused_swatch(&mut self, index: Option<usize>) -> bool {
        let clamped = index.filter(|&i| i < PALETTE_COUNT);
        if self.focused_swatch == clamped {
            return false;
        }
        self.focused_swatch = clamped;
        true
    }

    pub fn set_focused_favorite(&mut self, index: Option<usize>) -> bool {
        let clamped = index.filter(|&i| i < FAVORITE_COUNT);
        if self.focused_favorite == clamped {
            return false;
        }
        self.focused_favorite = clamped;
        true
    }

    /// Selects a palette swatch by index (`0..120`), preserving current alpha.
    pub fn select_swatch(&mut self, index: usize) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        self.select_swatch_against_base(index, self.snapshot.selected_color)
    }

    /// Flushes any dirty text drafts first, then selects swatch `index` so old
    /// drafts never overwrite the newly clicked swatch.
    pub fn select_swatch_with_flush(&mut self, index: usize) -> FlushBatch {
        if !self.snapshot.open || index >= PALETTE_COUNT {
            return FlushBatch::default();
        }
        let (mut batch, base) = self.flush_pending_drafts_with_base();
        if let Some(intent) = self.select_swatch_against_base(index, base) {
            batch.intents.push(intent);
        }
        batch
    }

    /// Selects one of the 7 favorite quick colors, preserving current alpha.
    pub fn select_favorite(&mut self, index: usize) -> Option<ColorPickerIntent> {
        if !self.snapshot.open || index >= FAVORITE_COUNT {
            return None;
        }
        self.select_favorite_against_base(index, self.snapshot.selected_color)
    }

    /// Flushes any dirty text drafts first, then selects favorite `index` so old
    /// drafts never overwrite the newly clicked favorite.
    pub fn select_favorite_with_flush(&mut self, index: usize) -> FlushBatch {
        if !self.snapshot.open || index >= FAVORITE_COUNT {
            return FlushBatch::default();
        }
        let (mut batch, base) = self.flush_pending_drafts_with_base();
        if let Some(intent) = self.select_favorite_against_base(index, base) {
            batch.intents.push(intent);
        }
        batch
    }

    /// Updates the in-progress HEX field draft, enforcing `maximumLength: 7`.
    /// Returns the clamped string if truncation occurred.
    pub fn set_hex_draft(&mut self, raw: &str) -> String {
        let clamped = truncate_chars(raw, HEX_MAX_LEN);
        self.hex_draft = clamped.clone();
        self.hex_invalid = ColorRgba::parse_hex_rgb(&self.hex_draft).is_none();
        self.mark_slot_dirty(TextFieldSlot::Hex);
        clamped
    }

    /// Commits the HEX draft on Enter or focus loss, preserving current alpha.
    pub fn commit_hex(&mut self) -> TextCommitOutcome {
        self.commit_slot(TextFieldSlot::Hex)
    }

    /// Updates the in-progress numeric RGB draft without truncating invalid
    /// values (so `"1000"` or `"-1"` is honestly marked invalid and rejected).
    pub fn set_rgb_draft(&mut self, channel: RgbChannel, raw: &str) {
        let idx = channel.index();
        self.rgb_drafts[idx] = raw.to_owned();
        self.rgb_invalid[idx] = parse_rgb_channel(raw).is_none();
        self.mark_slot_dirty(TextFieldSlot::Rgb(channel));
    }

    /// Commits one RGB numeric draft on Enter or focus loss, preserving other
    /// channels and current alpha.
    pub fn commit_rgb(&mut self, channel: RgbChannel) -> TextCommitOutcome {
        self.commit_slot(TextFieldSlot::Rgb(channel))
    }

    /// Commits one text slot against the current host-confirmed color.
    pub fn commit_slot(&mut self, slot: TextFieldSlot) -> TextCommitOutcome {
        if !self.snapshot.open {
            return TextCommitOutcome {
                intent: None,
                reverted_to: None,
            };
        }
        self.clear_slot_dirty(slot);
        self.commit_slot_against_base(slot, self.snapshot.selected_color)
    }

    /// Commits `slot` only if its revision still matches `expected_rev`, preventing
    /// stale deferred blur commits from clobbering newer edits or prior flushes.
    pub fn commit_slot_if_revision(
        &mut self,
        slot: TextFieldSlot,
        expected_rev: u64,
    ) -> Option<TextCommitOutcome> {
        if !self.snapshot.open || self.draft_revisions[slot.index()] != expected_rev {
            return None;
        }
        Some(self.commit_slot(slot))
    }

    /// Commits all dirty text drafts in edit order, chaining valid edits onto a
    /// temporary base color without mutating `snapshot.selected_color`.
    pub fn flush_pending_drafts(&mut self) -> FlushBatch {
        self.flush_pending_drafts_with_base().0
    }

    /// Commits only dirty slots whose `(slot, revision)` pairs still match `expected`,
    /// in edit order, chaining valid edits cleanly.
    pub fn flush_matching_revisions(&mut self, expected: &[(TextFieldSlot, u64)]) -> FlushBatch {
        if !self.snapshot.open || self.dirty_order.is_empty() || expected.is_empty() {
            return FlushBatch::default();
        }
        let slots: Vec<TextFieldSlot> = self
            .dirty_order
            .iter()
            .copied()
            .filter(|slot| expected.contains(&(*slot, self.draft_revisions[slot.index()])))
            .collect();
        self.flush_slots_with_base(slots).0
    }

    /// Starts a slider pointer drag and emits immediately for the press point
    /// if the integer slider step actually changes.
    pub fn begin_slider_drag(
        &mut self,
        target: SliderTarget,
        normalized: f64,
    ) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        self.active_drag = Some(target);
        self.active_drag_last = None;
        self.active_drag_base = None;
        self.apply_slider_normalized(target, normalized, true)
    }

    /// Flushes any dirty text drafts first (`onEditingFinished`), then begins the
    /// slider drag against the resulting effective color so valid drafts are kept
    /// while the slider action takes final precedence.
    pub fn begin_slider_drag_with_flush(
        &mut self,
        target: SliderTarget,
        normalized: f64,
    ) -> FlushBatch {
        if !self.snapshot.open {
            return FlushBatch::default();
        }
        let (mut batch, base) = self.flush_pending_drafts_with_base();
        let seeded_base = (base != self.snapshot.selected_color).then_some(base);
        self.active_drag = Some(target);
        self.active_drag_last = None;
        self.active_drag_base = seeded_base;
        if let Some(intent) = self.apply_slider_normalized(target, normalized, true) {
            batch.intents.push(intent);
        }
        batch
    }

    /// Updates an active slider drag. No-op when no drag is active or when the
    /// pointer remains on the current displayed integer slider step.
    pub fn update_slider_drag(&mut self, normalized: f64) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        let target = self.active_drag?;
        self.apply_slider_normalized(target, normalized, true)
    }

    /// Ends the active slider drag and re-arms duplicate suppression for retries.
    pub fn end_slider_drag(&mut self) {
        self.active_drag = None;
        self.active_drag_last = None;
        self.active_drag_base = None;
    }

    /// Steps a slider via keyboard arrows (`delta` e.g. `-1`, `+1`, `-10`, `+10`).
    /// No-op when the clamped integer slider step does not change.
    pub fn step_slider(&mut self, target: SliderTarget, delta: i16) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        self.step_slider_against_base(target, delta, self.snapshot.selected_color)
    }

    /// Flushes any dirty text drafts first, then steps the slider.
    pub fn step_slider_with_flush(&mut self, target: SliderTarget, delta: i16) -> FlushBatch {
        if !self.snapshot.open {
            return FlushBatch::default();
        }
        let (mut batch, base) = self.flush_pending_drafts_with_base();
        if let Some(intent) = self.step_slider_against_base(target, delta, base) {
            batch.intents.push(intent);
        }
        batch
    }

    /// Jumps a slider to its minimum (`0`) or maximum (`255` / `100`).
    /// No-op when the slider is already displaying that boundary step.
    pub fn set_slider_boundary(
        &mut self,
        target: SliderTarget,
        to_max: bool,
    ) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        self.set_slider_boundary_against_base(target, to_max, self.snapshot.selected_color)
    }

    /// Flushes any dirty text drafts first, then jumps the slider to its boundary.
    pub fn set_slider_boundary_with_flush(
        &mut self,
        target: SliderTarget,
        to_max: bool,
    ) -> FlushBatch {
        if !self.snapshot.open {
            return FlushBatch::default();
        }
        let (mut batch, base) = self.flush_pending_drafts_with_base();
        if let Some(intent) = self.set_slider_boundary_against_base(target, to_max, base) {
            batch.intents.push(intent);
        }
        batch
    }

    /// Requests closing via close button, Escape, or press outside the popup.
    pub fn request_close(&mut self) -> Option<ColorPickerIntent> {
        if !self.snapshot.open {
            return None;
        }
        self.active_drag = None;
        self.active_drag_last = None;
        self.active_drag_base = None;
        Some(ColorPickerIntent::Close)
    }

    /// Flushes any dirty text drafts first (`onEditingFinished`), then emits
    /// `Close` so valid edits are committed before closing and cannot fire afterward.
    pub fn request_close_with_flush(&mut self) -> FlushBatch {
        if !self.snapshot.open {
            return FlushBatch::default();
        }
        let mut batch = self.flush_pending_drafts();
        self.active_drag = None;
        self.active_drag_last = None;
        self.active_drag_base = None;
        batch.intents.push(ColorPickerIntent::Close);
        batch
    }

    fn mark_slot_dirty(&mut self, slot: TextFieldSlot) {
        let idx = slot.index();
        self.text_dirty[idx] = true;
        self.draft_revisions[idx] = self.draft_revisions[idx].wrapping_add(1);
        self.dirty_order.retain(|&existing| existing != slot);
        self.dirty_order.push(slot);
    }

    fn clear_slot_dirty(&mut self, slot: TextFieldSlot) {
        let idx = slot.index();
        self.text_dirty[idx] = false;
        self.draft_revisions[idx] = self.draft_revisions[idx].wrapping_add(1);
        self.dirty_order.retain(|&existing| existing != slot);
    }

    fn flush_pending_drafts_with_base(&mut self) -> (FlushBatch, ColorRgba) {
        if !self.snapshot.open || self.dirty_order.is_empty() {
            return (FlushBatch::default(), self.snapshot.selected_color);
        }
        let slots = std::mem::take(&mut self.dirty_order);
        self.flush_slots_with_base(slots)
    }

    fn flush_slots_with_base(&mut self, slots: Vec<TextFieldSlot>) -> (FlushBatch, ColorRgba) {
        let mut batch = FlushBatch::default();
        let mut base = self.snapshot.selected_color;
        for slot in slots {
            self.clear_slot_dirty(slot);
            let outcome = self.commit_slot_against_base(slot, base);
            if let Some(ColorPickerIntent::ColorEdited(next)) = outcome.intent {
                base = next;
                batch.intents.push(ColorPickerIntent::ColorEdited(next));
                batch
                    .post_commit_reverts
                    .push((slot, self.draft_revisions[slot.index()]));
            }
            batch.outcomes.push((slot, outcome));
        }
        (batch, base)
    }

    fn commit_slot_against_base(
        &mut self,
        slot: TextFieldSlot,
        base: ColorRgba,
    ) -> TextCommitOutcome {
        match slot {
            TextFieldSlot::Hex => match ColorRgba::parse_hex_rgb(&self.hex_draft) {
                Some((r, g, b)) => {
                    let next = ColorRgba::new(r, g, b, base.a);
                    let normalized = next.to_hex_rgb();
                    self.hex_draft = normalized;
                    self.hex_invalid = false;
                    let intent = self.emit_if_changed_against(base, next, false);
                    TextCommitOutcome {
                        intent,
                        reverted_to: None,
                    }
                }
                None => {
                    let reverted = base.to_hex_rgb();
                    self.hex_draft = reverted.clone();
                    self.hex_invalid = false;
                    TextCommitOutcome {
                        intent: None,
                        reverted_to: Some(reverted),
                    }
                }
            },
            TextFieldSlot::Rgb(channel) => {
                let idx = channel.index();
                match parse_rgb_channel(&self.rgb_drafts[idx]) {
                    Some(value) => {
                        let next = base.with_channel(channel, value);
                        self.rgb_drafts[idx] = value.to_string();
                        self.rgb_invalid[idx] = false;
                        let intent = self.emit_if_changed_against(base, next, false);
                        TextCommitOutcome {
                            intent,
                            reverted_to: None,
                        }
                    }
                    None => {
                        let reverted = base.channel(channel).to_string();
                        self.rgb_drafts[idx] = reverted.clone();
                        self.rgb_invalid[idx] = false;
                        TextCommitOutcome {
                            intent: None,
                            reverted_to: Some(reverted),
                        }
                    }
                }
            }
        }
    }

    fn select_swatch_against_base(
        &mut self,
        index: usize,
        base: ColorRgba,
    ) -> Option<ColorPickerIntent> {
        let swatch = palette_swatch(index)?;
        let next =
            ColorRgba::from_unit_f64(swatch.r, swatch.g, swatch.b, f64::from(base.a) / 255.0);
        // Guarantee byte-exact alpha preservation regardless of float rounding.
        let next = ColorRgba::new(next.r, next.g, next.b, base.a);
        self.emit_if_changed_against(base, next, false)
    }

    fn select_favorite_against_base(
        &mut self,
        index: usize,
        base: ColorRgba,
    ) -> Option<ColorPickerIntent> {
        if index >= FAVORITE_COUNT {
            return None;
        }
        let fav = favorite_colors(self.snapshot.dark_mode)[index];
        let next = ColorRgba::new(fav.r, fav.g, fav.b, base.a);
        self.emit_if_changed_against(base, next, false)
    }

    fn step_slider_against_base(
        &mut self,
        target: SliderTarget,
        delta: i16,
        base: ColorRgba,
    ) -> Option<ColorPickerIntent> {
        let current = current_slider_value(base, target);
        let next_val = (i16::from(current) + delta).clamp(0, i16::from(target.max_value())) as u8;
        if next_val == current {
            // Preserve the exact underlying alpha byte when the displayed step does not move.
            return None;
        }
        let next = color_with_slider_value(base, target, next_val);
        self.emit_if_changed_against(base, next, false)
    }

    fn set_slider_boundary_against_base(
        &mut self,
        target: SliderTarget,
        to_max: bool,
        base: ColorRgba,
    ) -> Option<ColorPickerIntent> {
        let current = current_slider_value(base, target);
        let value = if to_max { target.max_value() } else { 0 };
        if value == current {
            return None;
        }
        let next = color_with_slider_value(base, target, value);
        self.emit_if_changed_against(base, next, false)
    }

    fn apply_slider_normalized(
        &mut self,
        target: SliderTarget,
        normalized: f64,
        from_drag: bool,
    ) -> Option<ColorPickerIntent> {
        let norm = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            return None;
        };
        let base = if from_drag {
            self.active_drag_base
                .unwrap_or(self.snapshot.selected_color)
        } else {
            self.snapshot.selected_color
        };
        let current = current_slider_value(base, target);
        let value = (norm * f64::from(target.max_value()))
            .round()
            .clamp(0.0, f64::from(target.max_value())) as u8;
        if value == current {
            // Matching QML Slider `onMoved`: clicking or hovering the current displayed
            // integer step must not rewrite an underlying byte such as alpha=127 -> 128.
            return None;
        }
        let next = color_with_slider_value(base, target, value);
        self.emit_if_changed_against(base, next, from_drag)
    }

    fn emit_if_changed_against(
        &mut self,
        base: ColorRgba,
        next: ColorRgba,
        from_drag: bool,
    ) -> Option<ColorPickerIntent> {
        if next == base {
            return None;
        }
        if from_drag {
            if self.active_drag_last == Some(next) {
                return None;
            }
            self.active_drag_last = Some(next);
        }
        Some(ColorPickerIntent::ColorEdited(next))
    }
}

fn current_slider_value(base: ColorRgba, target: SliderTarget) -> u8 {
    match target {
        SliderTarget::Channel(ch) => base.channel(ch),
        SliderTarget::Alpha => base.alpha_percent(),
    }
}

fn color_with_slider_value(base: ColorRgba, target: SliderTarget, value: u8) -> ColorRgba {
    match target {
        SliderTarget::Channel(ch) => base.with_channel(ch, value),
        SliderTarget::Alpha => base.with_alpha_percent(value),
    }
}

fn rgb_drafts_for(color: ColorRgba) -> [String; 3] {
    [
        color.r.to_string(),
        color.g.to_string(),
        color.b.to_string(),
    ]
}

fn sanitize_snapshot(mut snapshot: ColorPickerSnapshot) -> ColorPickerSnapshot {
    if !snapshot.overlay_corner_radius.is_finite() || snapshot.overlay_corner_radius < 0.0 {
        snapshot.overlay_corner_radius = DEFAULT_OVERLAY_CORNER_RADIUS;
    }
    snapshot
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    match input.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => input[..byte_idx].to_owned(),
        None => input.to_owned(),
    }
}
