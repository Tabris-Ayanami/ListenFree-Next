//! ListenFree-style three-tab local track metadata editor (`MusicEditorDialog.qml`)
//! implemented as a reusable GPUI component with explicit save/search/match contracts.
//!
//! Semantic source of truth (read-only pinned reference
//! `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`):
//! - `music_player_desktop/pages/MusicEditorDialog.qml`
//! - `music_player_desktop/components/AppTheme.qml`
//! - `music_player_desktop/components/UiButton.qml`
//! - `music_player_desktop/components/RoundIconButton.qml`
//! - `music_player_desktop/components/CoverArt.qml`
//! - `music_player_desktop/AppShell.qml` (lines 656-659, 1600-1617)
//!
//! Explicit boundaries & honest differences:
//! - **Static surface (NOT final Liquid Glass)**: live blurred glass backdrop
//!   sampling belongs to Dot's shared interface layer. This component renders
//!   the exact `MusicEditorDialog.qml` / `AppTheme.qml` palette and borders
//!   without fabricating fake glass or blur.
//! - **Dialog scale motion**: GPUI CE in this repo's verified API surface does
//!   not expose an arbitrary subtree matrix scale transform; the 200ms
//!   `0.96 -> 1.0` present/exit animation scales the centered dialog shell
//!   bounds while keeping typography crisp at native resolution.
//! - **Original icons**: the close button uses the exact owner `close.svg`
//!   and the cover placeholder uses the byte-identical owner music icon.
//! - **No direct I/O, networking, or fake success**: this entity never reads or
//!   writes audio files, queries databases, or fetches metadata/lyrics. Hosts
//!   wire [`EditorCapabilities`] and handle [`EditorCommand`]. Un-wired
//!   actions remain honestly disabled.
//! - **Short/narrow overflow**: when the viewport is smaller than the QML
//!   preferred content height or width, the tab rail and Basic/File Info pages
//!   scroll vertically (and collapse 2-column rows to 1 column when
//!   `field_w < 120px`) instead of dropping controls.

pub mod layout;
pub mod model;

use meliora_ui_core::components::alert;
use std::{ops::Range, path::PathBuf, rc::Rc, time::Instant};

use cntp_i18n::tr;
use gpui::{
    App, AppContext, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    FontWeight, GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PaintQuad, ParentElement,
    Pixels, Point, Render, Rgba, ScrollHandle, ShapedLine, SharedString, StatefulInteractiveElement,
    Style, Styled, StyledImage, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window,
    anchored, deferred, div, fill, img, point, prelude::FluentBuilder, px, relative, rgb, rgba,
    size,
};
use meliora_ui_core::glass::{self, Material};

use crate::ui::{
    components::{
        icons::{LISTENFREE_MUSIC, icon},
        input::{EnrichedInputAction, PlayPause, TextInput},
        managed_image::{ManagedImageKey, managed_image},
        modal::{CloseModal, ModalActive},
        tooltip::build_tooltip,
    },
    theme::Theme,
    util::reduced_motion_enabled,
};

pub use self::layout::{EditorLayout, EditorPalette};
pub use self::model::{
    EditorArtworkRef, EditorCapabilities, EditorCommand, EditorDraft, EditorField, EditorSaveState,
    EditorSession, EditorTab, FormattedFileProperties, MetadataFill, TextBuffer, TrackEditorData,
    TrackEditorFields, TrackFileProperties, TrackIdentity,
};

/// Callback invoked when the editor emits an explicit user command to the host.
pub type EditorCommandHandler = Box<dyn Fn(EditorCommand, u64, &mut Window, &mut App) + 'static>;

/// Matches `playlist_view/listenfree_header.rs` and `settings/listenfree_shell.rs`.
fn is_dark_theme(theme: &Theme) -> bool {
    let bg = theme.background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

// ---------------------------------------------------------------------------
// Button motion state (UiButton.qml & RoundIconButton.qml)
// ---------------------------------------------------------------------------

struct UiButtonMotion {
    hovered: bool,
    pressed: bool,
    color_rgba: u32,
    color_target_rgba: u32,
    color_anim: Option<(Instant, u32)>,
    scale: f32,
    scale_target: f32,
    scale_anim: Option<(Instant, f32)>,
}

impl UiButtonMotion {
    fn new(palette: EditorPalette) -> Self {
        Self {
            hovered: false,
            pressed: false,
            color_rgba: palette.action_surface_rgba,
            color_target_rgba: palette.action_surface_rgba,
            color_anim: None,
            scale: 1.0,
            scale_target: 1.0,
            scale_anim: None,
        }
    }

    fn target_color(&self, palette: EditorPalette, enabled: bool) -> u32 {
        if !enabled {
            return palette.action_surface_rgba;
        }
        if self.pressed {
            palette.action_pressed_rgba
        } else if self.hovered {
            palette.action_hover_rgba
        } else {
            palette.action_surface_rgba
        }
    }

    fn retarget(&mut self, palette: EditorPalette, enabled: bool, now: Instant, reduce: bool) {
        self.advance(now, reduce);
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
        let target_color = self.target_color(palette, enabled);
        let target_scale = if enabled && self.pressed {
            layout::UI_BUTTON_PRESSED_SCALE
        } else {
            1.0
        };
        if target_color != self.color_target_rgba {
            self.color_target_rgba = target_color;
            self.color_anim = Some((now, self.color_rgba));
        }
        if (target_scale - self.scale_target).abs() > f32::EPSILON {
            self.scale_target = target_scale;
            self.scale_anim = Some((now, self.scale));
        }
        if reduce || !enabled {
            self.advance(now, true);
        }
    }

    fn advance(&mut self, now: Instant, reduce: bool) -> bool {
        if reduce {
            self.color_rgba = self.color_target_rgba;
            self.scale = self.scale_target;
            self.color_anim = None;
            self.scale_anim = None;
            return false;
        }
        if let Some((start, from)) = self.color_anim {
            let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let t = (elapsed_ms / layout::UI_BUTTON_COLOR_DURATION_MS).clamp(0.0, 1.0);
            self.color_rgba = layout::lerp_rgba(from, self.color_target_rgba, t);
            if t >= 1.0 {
                self.color_rgba = self.color_target_rgba;
                self.color_anim = None;
            }
        }
        if let Some((start, from)) = self.scale_anim {
            let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let (scale, done) =
                layout::interpolate_ui_button_scale(from, self.scale_target, elapsed_ms, false);
            self.scale = scale;
            if done {
                self.scale_anim = None;
            }
        }
        self.color_anim.is_some() || self.scale_anim.is_some()
    }
}

struct RoundButtonMotion {
    hovered: bool,
    pressed: bool,
    scale: f32,
    scale_target: f32,
    scale_anim: Option<(Instant, f32)>,
}

impl RoundButtonMotion {
    fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            scale: 1.0,
            scale_target: 1.0,
            scale_anim: None,
        }
    }

    fn retarget(&mut self, enabled: bool, now: Instant, reduce: bool) {
        self.advance(now, reduce);
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
        let target_scale = if !enabled {
            1.0
        } else if self.pressed {
            layout::ROUND_BUTTON_PRESSED_SCALE
        } else if self.hovered {
            layout::ROUND_BUTTON_HOVER_SCALE
        } else {
            1.0
        };
        if (target_scale - self.scale_target).abs() > f32::EPSILON {
            self.scale_target = target_scale;
            self.scale_anim = Some((now, self.scale));
        }
        if reduce || !enabled {
            self.advance(now, true);
        }
    }

    fn advance(&mut self, now: Instant, reduce: bool) -> bool {
        if reduce {
            self.scale = self.scale_target;
            self.scale_anim = None;
            return false;
        }
        if let Some((start, from)) = self.scale_anim {
            let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let (scale, done) =
                layout::interpolate_round_button_scale(from, self.scale_target, elapsed_ms, false);
            self.scale = scale;
            if done {
                self.scale_anim = None;
            }
        }
        self.scale_anim.is_some()
    }
}

// ---------------------------------------------------------------------------
// Reusable multiline / read-only selectable text area (IME + wrapping + cache)
// ---------------------------------------------------------------------------

struct VisualLineLayout {
    byte_range: Range<usize>,
    shaped: ShapedLine,
    y: Pixels,
}

struct VisualLayoutCache {
    content_version: u64,
    wrap_width_bits: u32,
    font: Font,
    font_size_bits: u32,
    color: Hsla,
    marked_range: Option<Range<usize>>,
    scale_factor_bits: u32,
    lines: Vec<VisualLineLayout>,
    total_height: Pixels,
}

struct TextAreaPrepaint {
    lines: Vec<(Pixels, ShapedLine)>,
    selection_quads: Vec<PaintQuad>,
    cursor_quad: Option<PaintQuad>,
    line_height: Pixels,
}

/// Multiline lyrics editor (and single-line read-only selectable file-path
/// viewer) backed by [`model::TextBuffer`] with full IME support via GPUI's
/// `EntityInputHandler`.
///
/// Uses a cached soft-wrapped `ShapedLine` vector invalidated only when content
/// version, wrap width, font, color, IME mark range, or DPI scale changes.
pub struct LyricsTextArea {
    focus_handle: FocusHandle,
    buffer: TextBuffer,
    content_version: u64,
    was_focused: bool,
    is_selecting: bool,
    scroll_y: Pixels,
    scroll_x: Pixels,
    selection_rgba: u32,
    text_color_override: Option<Hsla>,
    line_height_px: Pixels,
    last_bounds: Option<Bounds<Pixels>>,
    last_layout: Option<VisualLayoutCache>,
}

impl EventEmitter<SharedString> for LyricsTextArea {}

impl LyricsTextArea {
    pub fn new(
        cx: &mut App,
        focus_handle: FocusHandle,
        initial_text: String,
        read_only: bool,
        single_line: bool,
        line_height_px: f32,
    ) -> Entity<Self> {
        cx.new(|_| Self {
            focus_handle,
            buffer: TextBuffer::new(initial_text, read_only, single_line),
            content_version: 0,
            was_focused: false,
            is_selecting: false,
            scroll_y: px(0.0),
            scroll_x: px(0.0),
            selection_rgba: layout::EditorPalette::for_dark_mode(false).selection_rgba,
            text_color_override: None,
            line_height_px: px(line_height_px),
            last_bounds: None,
            last_layout: None,
        })
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn value(&self) -> &str {
        &self.buffer.text
    }

    pub fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        self.buffer.set_value(value);
        self.content_version = self.content_version.wrapping_add(1);
        self.scroll_y = px(0.0);
        self.scroll_x = px(0.0);
        self.last_layout = None;
        cx.notify();
    }

    pub fn set_style_colors(&mut self, selection_rgba: u32, text_color: Option<Hsla>) {
        self.selection_rgba = selection_rgba;
        self.text_color_override = text_color;
    }

    fn bump_and_emit(&mut self, emit: bool, cx: &mut Context<Self>) {
        self.content_version = self.content_version.wrapping_add(1);
        if emit {
            cx.emit(SharedString::from(self.buffer.text.clone()));
        }
        self.ensure_cursor_visible();
        cx.notify();
    }

    fn ensure_cursor_visible(&mut self) {
        let Some(bounds) = self.last_bounds else {
            return;
        };
        let Some(cache) = self.last_layout.as_ref() else {
            return;
        };
        if cache.content_version != self.content_version {
            return;
        }
        let cursor = self.buffer.cursor_offset();
        if self.buffer.single_line {
            let Some(line) = cache.lines.first() else {
                return;
            };
            let local = cursor
                .saturating_sub(line.byte_range.start)
                .min(line.shaped.text.len());
            let cursor_x = line.shaped.x_for_index(local);
            let viewport_w = bounds.size.width;
            let margin = px(12.0);
            if cursor_x < self.scroll_x + margin {
                self.scroll_x = (cursor_x - margin).max(px(0.0));
            } else if cursor_x > self.scroll_x + viewport_w - margin {
                self.scroll_x = (cursor_x + margin - viewport_w).max(px(0.0));
            }
            let max_scroll_x = (line.shaped.x_for_index(line.shaped.text.len()) - viewport_w
                + px(4.0))
            .max(px(0.0));
            self.scroll_x = self.scroll_x.clamp(px(0.0), max_scroll_x);
            return;
        }

        let Some(vis) = find_visual_line_for_offset(&cache.lines, cursor) else {
            return;
        };
        let top = vis.y;
        let bottom = vis.y + self.line_height_px;
        let viewport_h = bounds.size.height;
        if top < self.scroll_y {
            self.scroll_y = top.max(px(0.0));
        } else if bottom > self.scroll_y + viewport_h {
            self.scroll_y = (bottom - viewport_h).max(px(0.0));
        }
        let max_scroll_y = (cache.total_height - viewport_h).max(px(0.0));
        self.scroll_y = self.scroll_y.clamp(px(0.0), max_scroll_y);
    }

    fn space(&mut self, _: &PlayPause, _: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.read_only && self.buffer.replace_range(None, " ") {
            self.bump_and_emit(true, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.buffer.text.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(cache)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if cache.lines.is_empty() {
            return 0;
        }
        if self.buffer.single_line {
            let line = &cache.lines[0];
            let local_x = position.x - bounds.left() + self.scroll_x;
            return line.byte_range.start + line.shaped.closest_index_for_x(local_x);
        }
        let local_y = position.y - bounds.top() + self.scroll_y;
        if local_y < px(0.0) {
            return 0;
        }
        let lh: f32 = self.line_height_px.into();
        let row_idx = if lh > 0.0 {
            let y: f32 = local_y.into();
            (y / lh).floor().max(0.0) as usize
        } else {
            0
        };
        let line = cache
            .lines
            .get(row_idx.min(cache.lines.len().saturating_sub(1)))
            .unwrap_or(&cache.lines[0]);
        let local_x = position.x - bounds.left();
        let rel = line.shaped.closest_index_for_x(local_x);
        (line.byte_range.start + rel).min(line.byte_range.end)
    }

    fn move_vertical(&mut self, delta: isize, extend_selection: bool, cx: &mut Context<Self>) {
        let Some(cache) = self.last_layout.as_ref() else {
            return;
        };
        if cache.lines.is_empty() || self.buffer.single_line {
            return;
        }
        let cursor = self.buffer.cursor_offset();
        let Some(cur_idx) = cache
            .lines
            .iter()
            .position(|line| cursor >= line.byte_range.start && cursor <= line.byte_range.end)
        else {
            return;
        };
        let cur_line = &cache.lines[cur_idx];
        let local = cursor
            .saturating_sub(cur_line.byte_range.start)
            .min(cur_line.shaped.text.len());
        let target_x = cur_line.shaped.x_for_index(local);
        let next_idx = if delta < 0 {
            cur_idx.saturating_sub(delta.unsigned_abs())
        } else {
            (cur_idx + delta as usize).min(cache.lines.len().saturating_sub(1))
        };
        let next_line = &cache.lines[next_idx];
        let target_rel = next_line.shaped.closest_index_for_x(target_x);
        let target = (next_line.byte_range.start + target_rel).min(next_line.byte_range.end);
        let changed = if extend_selection {
            self.buffer.select_to(target)
        } else {
            self.buffer.move_to(target)
        };
        if changed {
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let offset = self.index_for_mouse_position(event.position);
        self.is_selecting = true;
        let changed = if event.click_count >= 3 {
            self.buffer.select_all()
        } else if event.modifiers.shift {
            self.buffer.select_to(offset)
        } else {
            self.buffer.move_to(offset)
        };
        if changed {
            self.ensure_cursor_visible();
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        let offset = self.index_for_mouse_position(event.position);
        if self.buffer.select_to(offset) {
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        let shift = mods.shift;

        // Let Escape and Tab/Shift+Tab bubble to TrackEditorDialog for close & focus trap.
        if key == "escape" || key == "tab" {
            return;
        }

        if ctrl {
            match key {
                "a" => {
                    if self.buffer.select_all() {
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "c" => {
                    let selected = self.buffer.selected_text();
                    if !selected.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "x" if !self.buffer.read_only => {
                    let selected = self.buffer.selected_text().to_owned();
                    if !selected.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected));
                        if self.buffer.replace_range(None, "") {
                            self.bump_and_emit(true, cx);
                        }
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "v" if !self.buffer.read_only => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                        && self.buffer.replace_range(None, &text)
                    {
                        self.bump_and_emit(true, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "backspace" if !self.buffer.read_only => {
                    if self.buffer.delete_word_backward() {
                        self.bump_and_emit(true, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "delete" if !self.buffer.read_only => {
                    if self.buffer.delete_word_forward() {
                        self.bump_and_emit(true, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "left" => {
                    let target = self.buffer.prev_word_boundary(self.buffer.cursor_offset());
                    let changed = if shift {
                        self.buffer.select_to(target)
                    } else {
                        self.buffer.move_to(target)
                    };
                    if changed {
                        self.ensure_cursor_visible();
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                "right" => {
                    let target = self.buffer.next_word_boundary(self.buffer.cursor_offset());
                    let changed = if shift {
                        self.buffer.select_to(target)
                    } else {
                        self.buffer.move_to(target)
                    };
                    if changed {
                        self.ensure_cursor_visible();
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }

        match key {
            "left" => {
                let target = if !shift && !self.buffer.selected_range.is_empty() {
                    self.buffer.selected_range.start
                } else {
                    self.buffer.prev_char_boundary(self.buffer.cursor_offset())
                };
                let changed = if shift {
                    self.buffer.select_to(target)
                } else {
                    self.buffer.move_to(target)
                };
                if changed {
                    self.ensure_cursor_visible();
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "right" => {
                let target = if !shift && !self.buffer.selected_range.is_empty() {
                    self.buffer.selected_range.end
                } else {
                    self.buffer.next_char_boundary(self.buffer.cursor_offset())
                };
                let changed = if shift {
                    self.buffer.select_to(target)
                } else {
                    self.buffer.move_to(target)
                };
                if changed {
                    self.ensure_cursor_visible();
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "up" if !self.buffer.single_line => {
                self.move_vertical(-1, shift, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            "down" if !self.buffer.single_line => {
                self.move_vertical(1, shift, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            "home" => {
                let range = self.buffer.current_line_range(self.buffer.cursor_offset());
                let changed = if shift {
                    self.buffer.select_to(range.start)
                } else {
                    self.buffer.move_to(range.start)
                };
                if changed {
                    self.ensure_cursor_visible();
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "end" => {
                let range = self.buffer.current_line_range(self.buffer.cursor_offset());
                let changed = if shift {
                    self.buffer.select_to(range.end)
                } else {
                    self.buffer.move_to(range.end)
                };
                if changed {
                    self.ensure_cursor_visible();
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "enter" if !self.buffer.read_only && !self.buffer.single_line => {
                if self.buffer.replace_range(None, "\n") {
                    self.bump_and_emit(true, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "backspace" if !self.buffer.read_only => {
                if self.buffer.delete_backward() {
                    self.bump_and_emit(true, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "delete" if !self.buffer.read_only => {
                if self.buffer.delete_forward() {
                    self.bump_and_emit(true, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn build_visual_layout(
        &self,
        wrap_width: Pixels,
        font: Font,
        font_size: Pixels,
        color: Hsla,
        scale_factor: f32,
        window: &mut Window,
    ) -> VisualLayoutCache {
        let logical = self.buffer.logical_line_ranges();
        let marked = self.buffer.marked_range.clone();
        let mut lines = Vec::with_capacity(logical.len());
        let mut y = px(0.0);

        let wrap_w: f32 = wrap_width.into();
        for range in logical {
            let line_str = &self.buffer.text[range.clone()];
            if self.buffer.single_line || line_str.is_empty() || wrap_w <= 1.0 {
                let shaped = shape_segment(
                    window,
                    line_str,
                    &range,
                    marked.as_ref(),
                    &font,
                    font_size,
                    color,
                );
                lines.push(VisualLineLayout {
                    byte_range: range,
                    shaped,
                    y,
                });
                y += self.line_height_px;
                continue;
            }

            let mut seg_offset = 0;
            while seg_offset < line_str.len() {
                let remaining = &line_str[seg_offset..];
                let rem_range = (range.start + seg_offset)..range.end;
                let full_shaped = shape_segment(
                    window,
                    remaining,
                    &rem_range,
                    marked.as_ref(),
                    &font,
                    font_size,
                    color,
                );
                let fit_idx = full_shaped.index_for_x(wrap_width);
                let Some(fit_end) = fit_idx else {
                    lines.push(VisualLineLayout {
                        byte_range: rem_range,
                        shaped: full_shaped,
                        y,
                    });
                    y += self.line_height_px;
                    break;
                };
                if fit_end >= remaining.len() {
                    lines.push(VisualLineLayout {
                        byte_range: rem_range,
                        shaped: full_shaped,
                        y,
                    });
                    y += self.line_height_px;
                    break;
                }
                let break_len = model::pick_wrap_break(remaining, fit_end);
                let seg_range = (range.start + seg_offset)..(range.start + seg_offset + break_len);
                let shaped = shape_segment(
                    window,
                    &remaining[..break_len],
                    &seg_range,
                    marked.as_ref(),
                    &font,
                    font_size,
                    color,
                );
                lines.push(VisualLineLayout {
                    byte_range: seg_range,
                    shaped,
                    y,
                });
                y += self.line_height_px;
                seg_offset += break_len;
            }
        }

        VisualLayoutCache {
            content_version: self.content_version,
            wrap_width_bits: wrap_w.to_bits(),
            font,
            font_size_bits: f32::from(font_size).to_bits(),
            color,
            marked_range: marked,
            scale_factor_bits: scale_factor.to_bits(),
            lines,
            total_height: y,
        }
    }
}

fn shape_segment(
    window: &mut Window,
    slice: &str,
    abs_range: &Range<usize>,
    marked: Option<&Range<usize>>,
    font: &Font,
    font_size: Pixels,
    color: Hsla,
) -> ShapedLine {
    let display: SharedString = slice.to_owned().into();
    let base_run = TextRun {
        len: display.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    };
    let runs = if let Some(m) = marked
        && m.end > abs_range.start
        && m.start < abs_range.end
    {
        let local_start = m.start.saturating_sub(abs_range.start).min(display.len());
        let local_end = m.end.saturating_sub(abs_range.start).min(display.len());
        vec![
            TextRun {
                len: local_start,
                ..base_run.clone()
            },
            TextRun {
                len: local_end.saturating_sub(local_start),
                underline: Some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                ..base_run.clone()
            },
            TextRun {
                len: display.len().saturating_sub(local_end),
                ..base_run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
    } else if display.is_empty() {
        vec![TextRun { len: 0, ..base_run }]
    } else {
        vec![base_run]
    };
    window
        .text_system()
        .shape_line(display, font_size, &runs, None)
}

fn find_visual_line_for_offset<'a>(
    lines: &'a [VisualLineLayout],
    offset: usize,
) -> Option<&'a VisualLineLayout> {
    lines
        .iter()
        .find(|line| offset >= line.byte_range.start && offset <= line.byte_range.end)
        .or_else(|| lines.last())
}

impl EntityInputHandler for LyricsTextArea {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.buffer.range_from_utf16(&range_utf16);
        actual_range.replace(self.buffer.range_to_utf16(&range));
        Some(self.buffer.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selected_range),
            reversed: self.buffer.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.buffer
            .marked_range
            .as_ref()
            .map(|r| self.buffer.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.unmark() {
            self.bump_and_emit(true, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer.replace_range(range_utf16.as_ref(), new_text) {
            self.bump_and_emit(true, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer.replace_and_mark(
            range_utf16.as_ref(),
            new_text,
            new_selected_range_utf16.as_ref(),
        ) {
            // Defer emission until unmark_text commits IME composition.
            self.bump_and_emit(false, cx);
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let cache = self.last_layout.as_ref()?;
        let range = self.buffer.range_from_utf16(&range_utf16);
        let vis = find_visual_line_for_offset(&cache.lines, range.start)?;
        let local_start = range
            .start
            .saturating_sub(vis.byte_range.start)
            .min(vis.shaped.text.len());
        let local_end = range
            .end
            .saturating_sub(vis.byte_range.start)
            .min(vis.shaped.text.len());
        let top = bounds.top() + vis.y - self.scroll_y;
        Some(Bounds::from_corners(
            point(
                bounds.left() + vis.shaped.x_for_index(local_start) - self.scroll_x,
                top,
            ),
            point(
                bounds.left() + vis.shaped.x_for_index(local_end) - self.scroll_x,
                top + self.line_height_px,
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let cache = self.last_layout.as_ref()?;
        if cache.content_version != self.content_version {
            return None;
        }
        let abs = self.index_for_mouse_position(point);
        Some(self.buffer.offset_to_utf16(abs))
    }
}

impl Focusable for LyricsTextArea {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

struct LyricsTextElement {
    editor: Entity<LyricsTextArea>,
}

impl IntoElement for LyricsTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LyricsTextElement {
    type RequestLayoutState = ();
    type PrepaintState = TextAreaPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font = style.font();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let scale_factor = window.scale_factor();

        let (
            selected_range,
            cursor,
            read_only,
            single_line,
            line_height,
            selection_rgba,
            color,
            focus_handle,
            was_focused,
            cache_valid,
        ) = {
            let ed = self.editor.read(cx);
            let color = ed.text_color_override.unwrap_or(style.color);
            let wrap_bits = f32::from(bounds.size.width).to_bits();
            let valid = ed.last_layout.as_ref().is_some_and(|c| {
                c.content_version == ed.content_version
                    && c.wrap_width_bits == wrap_bits
                    && c.font == font
                    && c.font_size_bits == f32::from(font_size).to_bits()
                    && c.color == color
                    && c.marked_range == ed.buffer.marked_range
                    && c.scale_factor_bits == scale_factor.to_bits()
            });
            (
                ed.buffer.selected_range.clone(),
                ed.buffer.cursor_offset(),
                ed.buffer.read_only,
                ed.buffer.single_line,
                ed.line_height_px,
                ed.selection_rgba,
                color,
                ed.focus_handle.clone(),
                ed.was_focused,
                valid,
            )
        };

        let focused = focus_handle.is_focused(window);
        if was_focused && !focused {
            self.editor.update(cx, |ed, cx| {
                if ed.buffer.unmark() {
                    ed.bump_and_emit(true, cx);
                }
                ed.was_focused = false;
            });
        } else if !was_focused && focused {
            self.editor.update(cx, |ed, _| {
                ed.was_focused = true;
            });
        }

        if !cache_valid {
            let rebuilt = self.editor.read(cx).build_visual_layout(
                bounds.size.width,
                font,
                font_size,
                color,
                scale_factor,
                window,
            );
            self.editor.update(cx, |ed, _| {
                ed.last_layout = Some(rebuilt);
            });
        }

        let theme_caret = cx.global::<Theme>().caret_color;
        let selection_color = rgba(selection_rgba);
        let mut lines_to_paint = Vec::new();
        let mut selection_quads = Vec::new();
        let mut cursor_quad = None;

        self.editor.update(cx, |ed, _| {
            ed.last_bounds = Some(bounds);
            let Some(cache) = ed.last_layout.as_ref() else {
                return;
            };
            let max_scroll_y = (cache.total_height - bounds.size.height).max(px(0.0));
            if ed.scroll_y > max_scroll_y {
                ed.scroll_y = max_scroll_y;
            }
            let effective_scroll_y = ed.scroll_y;
            let effective_scroll_x = ed.scroll_x;
            let view_top = effective_scroll_y;
            let view_bottom = effective_scroll_y + bounds.size.height;

            for vis in &cache.lines {
                if !single_line && (vis.y + line_height < view_top || vis.y > view_bottom) {
                    continue;
                }
                let origin_y = if single_line {
                    bounds.top() + (bounds.size.height - line_height) * 0.5
                } else {
                    bounds.top() + vis.y - effective_scroll_y
                };

                if !selected_range.is_empty()
                    && selected_range.end > vis.byte_range.start
                    && selected_range.start < vis.byte_range.end
                {
                    let ls = selected_range
                        .start
                        .saturating_sub(vis.byte_range.start)
                        .min(vis.shaped.text.len());
                    let le = selected_range
                        .end
                        .saturating_sub(vis.byte_range.start)
                        .min(vis.shaped.text.len());
                    selection_quads.push(fill(
                        Bounds::from_corners(
                            point(
                                bounds.left() + vis.shaped.x_for_index(ls) - effective_scroll_x,
                                origin_y,
                            ),
                            point(
                                bounds.left() + vis.shaped.x_for_index(le) - effective_scroll_x,
                                origin_y + line_height,
                            ),
                        ),
                        selection_color,
                    ));
                }

                lines_to_paint.push((origin_y, vis.shaped.clone()));
            }

            if focused
                && !read_only
                && selected_range.is_empty()
                && let Some(vis) = find_visual_line_for_offset(&cache.lines, cursor)
            {
                let local = cursor
                    .saturating_sub(vis.byte_range.start)
                    .min(vis.shaped.text.len());
                let origin_y = if single_line {
                    bounds.top() + (bounds.size.height - line_height) * 0.5
                } else {
                    bounds.top() + vis.y - effective_scroll_y
                };
                cursor_quad = Some(fill(
                    Bounds::new(
                        point(
                            bounds.left() + vis.shaped.x_for_index(local) - effective_scroll_x,
                            origin_y,
                        ),
                        size(px(1.0), line_height),
                    ),
                    theme_caret,
                ));
            }
        });

        TextAreaPrepaint {
            lines: lines_to_paint,
            selection_quads,
            cursor_quad,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, read_only, scroll_x) = {
            let ed = self.editor.read(cx);
            (ed.focus_handle.clone(), ed.buffer.read_only, ed.scroll_x)
        };
        if !read_only {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.editor.clone()),
                cx,
            );
        }
        for quad in prepaint.selection_quads.drain(..) {
            window.paint_quad(quad);
        }
        for (origin_y, shaped) in prepaint.lines.drain(..) {
            let origin = point(bounds.left() - scroll_x, origin_y);
            let _ = shaped.paint(
                origin,
                prepaint.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if let Some(cursor) = prepaint.cursor_quad.take() {
            window.paint_quad(cursor);
        }
    }
}

impl Render for LyricsTextArea {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let read_only = self.buffer.read_only;
        let single_line = self.buffer.single_line;
        div()
            .id(("lf-track-editor-textarea", cx.entity_id()))
            .relative()
            .size_full()
            .overflow_hidden()
            .key_context("LyricsTextArea")
            .track_focus(&self.focus_handle)
            .role(gpui::Role::TextInput)
            .cursor(CursorStyle::IBeam)
            .when(!read_only, |this| this.on_action(cx.listener(Self::space)))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .when(!single_line, |this| {
                this.on_scroll_wheel(cx.listener(
                    |this, ev: &gpui::ScrollWheelEvent, window, cx| {
                        let dy: f32 = ev.delta.pixel_delta(window.line_height()).y.into();
                        let Some(bounds) = this.last_bounds else {
                            return;
                        };
                        let Some(cache) = this.last_layout.as_ref() else {
                            return;
                        };
                        let max_scroll_y = (cache.total_height - bounds.size.height).max(px(0.0));
                        let next = (this.scroll_y - px(dy)).clamp(px(0.0), max_scroll_y);
                        if next != this.scroll_y {
                            this.scroll_y = next;
                            cx.notify();
                        }
                        cx.stop_propagation();
                    },
                ))
            })
            .child(LyricsTextElement {
                editor: cx.entity(),
            })
    }
}

// ---------------------------------------------------------------------------
// TrackEditorDialog entity (MusicEditorDialog.qml)
// ---------------------------------------------------------------------------

pub struct TrackEditorDialog {
    session: EditorSession,
    on_command: Option<EditorCommandHandler>,
    dialog_focus: FocusHandle,
    basic_inputs: [Entity<TextInput>; 10],
    basic_focus_handles: [FocusHandle; 10],
    lyrics_editor: Entity<LyricsTextArea>,
    path_field: Entity<LyricsTextArea>,
    tab_rail_scroll: ScrollHandle,
    basic_scroll: ScrollHandle,
    properties_scroll: ScrollHandle,
    suppress_sync: bool,
    pending_focus_capture: bool,
    reduce_motion_override: Option<bool>,
    dark_mode_override: Option<bool>,

    // Animations (stopped cleanly when settled -> 0 idle frames).
    dialog_opacity: f32,
    dialog_scale: f32,
    dialog_anim: Option<(Instant, f32, f32, f32, f32)>,
    tab_pos: f32,
    tab_anim: Option<(Instant, f32, f32)>,
    hovered_tab: Option<usize>,
    save_btn_motion: UiButtonMotion,
    close_btn_motion: RoundButtonMotion,
    search_btn_motion: UiButtonMotion,
    match_btn_motion: UiButtonMotion,
}

impl TrackEditorDialog {
    pub fn new(
        cx: &mut App,
        capabilities: EditorCapabilities,
        on_command: impl Fn(EditorCommand, u64, &mut Window, &mut App) + 'static,
    ) -> Entity<Self> {
        let light = EditorPalette::for_dark_mode(false);
        cx.new(|cx| {
            let dialog_focus = cx.focus_handle();
            let basic_focus_handles: [FocusHandle; 10] = std::array::from_fn(|_| cx.focus_handle());

            let basic_inputs: [Entity<TextInput>; 10] = std::array::from_fn(|idx| {
                let focus = basic_focus_handles[idx].clone();
                let next_focus = basic_focus_handles[(idx + 1) % 10].clone();
                let prev_focus = basic_focus_handles[(idx + 9) % 10].clone();
                let handler = Box::new(
                    move |action: EnrichedInputAction, window: &mut Window, cx: &mut App| {
                        match action {
                            EnrichedInputAction::Next => next_focus.focus(window, cx),
                            EnrichedInputAction::Previous => prev_focus.focus(window, cx),
                            // Explicit Save button is the commit trigger (matches QML).
                            EnrichedInputAction::Accept => {}
                        }
                    },
                );
                let input = TextInput::new(cx, focus, None, None, Some(handler));
                let field = EditorField::BASIC_FIELDS[idx];
                cx.subscribe(
                    &input,
                    move |this: &mut Self, _, value: &SharedString, cx| {
                        if !this.suppress_sync && this.session.set_field(field, value.to_string()) {
                            cx.notify();
                        }
                    },
                )
                .detach();
                input
            });

            let lyrics_focus = cx.focus_handle();
            let lyrics_editor = LyricsTextArea::new(
                cx,
                lyrics_focus,
                String::new(),
                false,
                false,
                layout::LYRICS_LINE_HEIGHT,
            );
            cx.subscribe(
                &lyrics_editor,
                |this: &mut Self, _, value: &SharedString, cx| {
                    if !this.suppress_sync
                        && this
                            .session
                            .set_field(EditorField::Lyrics, value.to_string())
                    {
                        cx.notify();
                    }
                },
            )
            .detach();

            let path_focus = cx.focus_handle();
            let path_field = LyricsTextArea::new(
                cx,
                path_focus,
                String::new(),
                true,
                true,
                layout::FIELD_INPUT_HEIGHT,
            );

            Self {
                session: EditorSession::new(capabilities),
                on_command: Some(Box::new(on_command)),
                dialog_focus,
                basic_inputs,
                basic_focus_handles,
                lyrics_editor,
                path_field,
                tab_rail_scroll: ScrollHandle::new(),
                basic_scroll: ScrollHandle::new(),
                properties_scroll: ScrollHandle::new(),
                suppress_sync: false,
                pending_focus_capture: false,
                reduce_motion_override: None,
                dark_mode_override: None,
                dialog_opacity: 0.0,
                dialog_scale: layout::DIALOG_INITIAL_SCALE,
                dialog_anim: None,
                tab_pos: 0.0,
                tab_anim: None,
                hovered_tab: None,
                save_btn_motion: UiButtonMotion::new(light),
                close_btn_motion: RoundButtonMotion::new(),
                search_btn_motion: UiButtonMotion::new(light),
                match_btn_motion: UiButtonMotion::new(light),
            }
        })
    }

    pub fn set_capabilities(&mut self, capabilities: EditorCapabilities, cx: &mut Context<Self>) {
        self.session.set_capabilities(capabilities);
        cx.notify();
    }

    pub fn set_dark_mode_override(&mut self, dark_mode: Option<bool>, cx: &mut Context<Self>) {
        self.dark_mode_override = dark_mode;
        cx.notify();
    }

    pub fn set_reduce_motion_override(
        &mut self,
        reduce_motion: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        self.reduce_motion_override = reduce_motion;
        cx.notify();
    }

    pub(super) fn metadata_return_focus(&self)->FocusHandle {self.basic_focus_handles[0].clone()}
    pub(super) fn lyric_return_focus(&self,cx:&App)->FocusHandle {self.lyrics_editor.read(cx).focus_handle().clone()}

    pub fn session(&self) -> &EditorSession {
        &self.session
    }

    pub fn active_session_generation(&self) -> u64 {
        self.session.session_generation()
    }

    pub fn active_save_generation(&self) -> u64 {
        self.session.save_generation()
    }

    /// Opens the editor for `data` on `initial_tab`, resetting any prior draft,
    /// artwork replacement, error state, and in-flight generation guards.
    pub fn open_track(
        &mut self,
        data: TrackEditorData,
        initial_tab: EditorTab,
        cx: &mut Context<Self>,
    ) {
        self.session.open_track(data, initial_tab);
        self.sync_inputs_from_draft(cx);
        let tab_f = initial_tab.index() as f32;
        self.tab_pos = tab_f;
        self.tab_anim = None;
        self.pending_focus_capture = true;
        self.start_dialog_transition(1.0, 1.0, self.effective_reduce_motion(cx));
        cx.notify();
    }

    /// Programmatically closes the dialog without emitting `EditorCommand::Close`.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.session.is_open() {
            self.session.close_silently();
            self.start_dialog_transition(
                0.0,
                layout::DIALOG_INITIAL_SCALE,
                self.effective_reduce_motion(cx),
            );
            cx.notify();
        }
    }

    pub fn select_tab(&mut self, tab: EditorTab, cx: &mut Context<Self>) {
        if !self.session.is_open() || self.session.selected_tab() == tab {
            return;
        }
        self.session.select_tab(tab);
        let target = tab.index() as f32;
        if self.effective_reduce_motion(cx) {
            self.tab_pos = target;
            self.tab_anim = None;
        } else {
            self.tab_anim = Some((Instant::now(), self.tab_pos, target));
        }
        cx.notify();
    }

    pub fn finish_save_ok(
        &mut self,
        track_id: i64,
        track_path: &str,
        save_generation: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied = self
            .session
            .finish_save_ok(track_id, track_path, save_generation);
        if applied {
            self.start_dialog_transition(
                0.0,
                layout::DIALOG_INITIAL_SCALE,
                self.effective_reduce_motion(cx),
            );
            cx.notify();
        }
        applied
    }

    pub fn finish_save_err(
        &mut self,
        track_id: i64,
        track_path: &str,
        save_generation: u64,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied =
            self.session
                .finish_save_err(track_id, track_path, save_generation, message.into());
        if applied {
            self.sync_inputs_from_draft(cx);
            cx.notify();
        }
        applied
    }

    pub fn apply_metadata_fill(
        &mut self,
        track_id: i64,
        track_path: &str,
        expected_session_generation: u64,
        fill: MetadataFill,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied = self.session.apply_metadata_fill(
            track_id,
            track_path,
            expected_session_generation,
            fill,
        );
        if applied {
            self.sync_inputs_from_draft(cx);
            let target = self.session.selected_tab().index() as f32;
            if self.effective_reduce_motion(cx) {
                self.tab_pos = target;
                self.tab_anim = None;
            } else if (self.tab_pos - target).abs() > f32::EPSILON {
                self.tab_anim = Some((Instant::now(), self.tab_pos, target));
            }
            cx.notify();
        }
        applied
    }

    pub fn apply_lyrics_match(
        &mut self,
        track_id: i64,
        track_path: &str,
        expected_session_generation: u64,
        lyrics: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied = self.session.apply_lyrics_match(
            track_id,
            track_path,
            expected_session_generation,
            lyrics,
        );
        if applied {
            self.sync_inputs_from_draft(cx);
            let target = self.session.selected_tab().index() as f32;
            if self.effective_reduce_motion(cx) {
                self.tab_pos = target;
                self.tab_anim = None;
            } else if (self.tab_pos - target).abs() > f32::EPSILON {
                self.tab_anim = Some((Instant::now(), self.tab_pos, target));
            }
            cx.notify();
        }
        applied
    }

    fn effective_reduce_motion(&self, cx: &App) -> bool {
        self.reduce_motion_override
            .unwrap_or_else(|| reduced_motion_enabled(cx))
    }

    fn effective_dark_mode(&self, cx: &App) -> bool {
        self.dark_mode_override
            .unwrap_or_else(|| is_dark_theme(cx.global::<Theme>()))
    }

    fn start_dialog_transition(&mut self, to_opacity: f32, to_scale: f32, reduce: bool) {
        if reduce {
            self.dialog_opacity = to_opacity;
            self.dialog_scale = to_scale;
            self.dialog_anim = None;
            if !self.session.is_open() && to_opacity <= layout::DIALOG_VISIBLE_OPACITY_EPS {
                self.session.finish_exit_animation();
            }
        } else {
            self.dialog_anim = Some((
                Instant::now(),
                self.dialog_opacity,
                to_opacity,
                self.dialog_scale,
                to_scale,
            ));
        }
    }

    fn sync_inputs_from_draft(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.session.draft() else {
            return;
        };
        let fields = draft.fields.clone();
        let path = draft.track_path.clone();

        self.suppress_sync = true;
        for (idx, field) in EditorField::BASIC_FIELDS.iter().enumerate() {
            let value: SharedString = fields.get(*field).to_owned().into();
            self.basic_inputs[idx].update(cx, |input, cx| {
                input.set_value(cx, value);
            });
        }
        self.lyrics_editor.update(cx, |editor, cx| {
            editor.set_value(fields.lyrics, cx);
        });
        self.path_field.update(cx, |editor, cx| {
            editor.set_value(path, cx);
        });
        self.suppress_sync = false;
    }

    fn emit_command(&mut self, cmd: EditorCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_command.take() {
            handler(cmd, self.session.save_generation(), window, cx);
            self.on_command = Some(handler);
        }
    }

    fn request_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_gen, cmd)) = self.session.request_save() {
            // The write is expressly committed by Save. Drop text focus while it
            // is in flight so further keyboard/IME input cannot change that draft.
            self.dialog_focus.focus(window, cx);
            cx.notify();
            self.emit_command(cmd, window, cx);
        }
    }

    fn request_search_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = self.session.request_search_metadata() {
            self.emit_command(cmd, window, cx);
        }
    }

    fn request_match_lyrics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = self.session.request_match_lyrics() {
            self.emit_command(cmd, window, cx);
        }
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = self.session.request_close() {
            self.start_dialog_transition(
                0.0,
                layout::DIALOG_INITIAL_SCALE,
                self.effective_reduce_motion(cx),
            );
            cx.notify();
            self.emit_command(cmd, window, cx);
        }
    }

    fn cycle_tab_focus(&self, reverse: bool, window: &mut Window, cx: &mut App) {
        match self.session.selected_tab() {
            EditorTab::Basic => {
                let current = self
                    .basic_focus_handles
                    .iter()
                    .position(|h| h.is_focused(window));
                let next = match current {
                    Some(idx) if reverse => (idx + 9) % 10,
                    Some(idx) => (idx + 1) % 10,
                    None if reverse => 9,
                    None => 0,
                };
                self.basic_focus_handles[next].focus(window, cx);
            }
            EditorTab::Lyrics => {
                self.lyrics_editor.read(cx).focus_handle().focus(window, cx);
            }
            EditorTab::Properties => {
                self.path_field.read(cx).focus_handle().focus(window, cx);
            }
        }
    }

    fn handle_dialog_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.session.is_open() {
            return;
        }
        match ev.keystroke.key.as_str() {
            "escape" => {
                window.prevent_default();
                cx.stop_propagation();
                self.request_close(window, cx);
            }
            "tab" => {
                window.prevent_default();
                cx.stop_propagation();
                self.cycle_tab_focus(ev.keystroke.modifiers.shift, window, cx);
            }
            k if k.eq_ignore_ascii_case("s")
                && (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
                && !ev.keystroke.modifiers.alt =>
            {
                window.prevent_default();
                cx.stop_propagation();
                self.request_save(window, cx);
            }
            _ => {}
        }
    }

    fn advance_animations(&mut self, palette: EditorPalette, reduce: bool) -> bool {
        let now = Instant::now();
        let mut animating = false;

        if let Some((start, from_o, to_o, from_s, to_s)) = self.dialog_anim {
            let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let (op, op_done) = layout::interpolate_dialog_value(from_o, to_o, elapsed_ms, reduce);
            let (sc, sc_done) = layout::interpolate_dialog_value(from_s, to_s, elapsed_ms, reduce);
            self.dialog_opacity = op;
            self.dialog_scale = sc;
            if op_done && sc_done {
                self.dialog_anim = None;
                if !self.session.is_open() && op <= layout::DIALOG_VISIBLE_OPACITY_EPS {
                    self.session.finish_exit_animation();
                }
            } else {
                animating = true;
            }
        }

        if let Some((start, from, to)) = self.tab_anim {
            let elapsed_ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let (pos, done) = layout::interpolate_tab_position(from, to, elapsed_ms, reduce);
            self.tab_pos = pos;
            if done {
                self.tab_anim = None;
            } else {
                animating = true;
            }
        }

        let caps = self.session.capabilities();
        let save_enabled = self.session.is_open() && caps.save && !self.session.is_saving();
        let search_enabled = self.session.is_open() && caps.search_metadata;
        let match_enabled = self.session.is_open() && caps.match_lyrics;

        self.save_btn_motion
            .retarget(palette, save_enabled, now, reduce);
        self.close_btn_motion
            .retarget(self.session.is_open(), now, reduce);
        self.search_btn_motion
            .retarget(palette, search_enabled, now, reduce);
        self.match_btn_motion
            .retarget(palette, match_enabled, now, reduce);

        animating
            || self.save_btn_motion.advance(now, reduce)
            || self.close_btn_motion.advance(now, reduce)
            || self.search_btn_motion.advance(now, reduce)
            || self.match_btn_motion.advance(now, reduce)
    }

    fn render_cover(
        &self,
        draft: &EditorDraft,
        palette: EditorPalette,
        dark: bool,
    ) -> impl IntoElement {
        let artwork = draft
            .effective_artwork()
            .cloned()
            .filter(EditorArtworkRef::is_local_only);
        let track_id = draft.track_id;
        div()
            .absolute()
            .left(px(layout::COVER_X))
            .top(px(layout::COVER_Y))
            .size(px(layout::COVER_SIZE))
            .rounded(px(layout::COVER_RADIUS))
            .overflow_hidden()
            .shadow_md()
            .border_1()
            .border_color(if dark {
                rgba(0xffffff_26)
            } else {
                rgba(0x000000_14)
            })
            .child(
                div()
                    .absolute()
                    .left(px(1.0))
                    .top(px(1.0))
                    .right(px(1.0))
                    .bottom(px(1.0))
                    .rounded(px((layout::COVER_RADIUS - 1.0).max(0.0)))
                    .bg(rgb(palette.cover_placeholder_rgb))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(LISTENFREE_MUSIC)
                            .size(px(layout::COVER_PLACEHOLDER_ICON_SIZE))
                            .text_color(rgba(palette.cover_placeholder_glyph_rgba)),
                    ),
            )
            .when_some(artwork, |this, art| match art {
                EditorArtworkRef::EmbeddedTrack(path) => this.child(
                    managed_image(
                        ("lf-track-editor-cover", track_id as u64),
                        ManagedImageKey::track_file(&PathBuf::from(path)),
                    )
                    .thumb_max(260)
                    .uncached()
                    .absolute()
                    .inset_0()
                    .size(px(layout::COVER_SIZE))
                    .rounded(px(layout::COVER_RADIUS))
                    .object_fit(ObjectFit::Cover),
                ),
                EditorArtworkRef::ImagePath(path) => this.child(
                    img(PathBuf::from(path))
                        .absolute()
                        .inset_0()
                        .size(px(layout::COVER_SIZE))
                        .rounded(px(layout::COVER_RADIUS))
                        .object_fit(ObjectFit::Cover),
                ),
                EditorArtworkRef::InternalUri(uri) => this.child(
                    img(SharedString::from(uri))
                        .absolute()
                        .inset_0()
                        .size(px(layout::COVER_SIZE))
                        .rounded(px(layout::COVER_RADIUS))
                        .object_fit(ObjectFit::Cover),
                ),
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ui_button(
        id: &'static str,
        label: SharedString,
        width: Option<f32>,
        height: f32,
        emphasized: bool,
        enabled: bool,
        motion: &UiButtonMotion,
        palette: EditorPalette,
        dark: bool,
        accent: (Rgba, Rgba),
        tooltip_text: Option<SharedString>,
        on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
        on_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
        on_up: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let base_h = height;
        let scaled_w = width.map(|w| w * motion.scale);
        let scaled_h = base_h * motion.scale;
        let inset_y = (base_h - scaled_h) * 0.5;
        let inset_x = width.map_or(0.0, |w| (w - w * motion.scale) * 0.5);
        let on_up = Rc::new(on_up);
        let on_up_out = Rc::clone(&on_up);

        let (accent_bg, accent_text) = accent;
        let surface_bg = if emphasized {
            accent_bg
        } else if enabled && motion.pressed {
            glass::pill_tint(dark, true)
        } else if enabled && motion.hovered {
            glass::pill_hover_tint(dark, false)
        } else {
            glass::pill_tint(dark, false)
        };
        let border_col = if emphasized {
            rgba(0xffffff_4c)
        } else {
            glass::rim_border(dark)
        };
        let state_overlay = if emphasized && enabled {
            if motion.pressed {
                rgba(0x000000_20)
            } else if motion.hovered {
                rgba(0xffffff_18)
            } else {
                rgba(0x000000_00)
            }
        } else {
            rgba(0x000000_00)
        };

        div()
            .id(id)
            .relative()
            .when_some(width, |this, w| this.w(px(w)))
            .when(width.is_none(), |this| {
                this.min_w(px(layout::SEARCH_BUTTON_MIN_WIDTH))
            })
            .h(px(base_h))
            .flex_shrink_0()
            .opacity(if enabled {
                1.0
            } else {
                layout::DISABLED_OPACITY
            })
            .when_some(tooltip_text, |this, text| this.tooltip(build_tooltip(text)))
            .when(enabled, |this| {
                this.cursor_pointer()
                    .on_hover(on_hover)
                    .on_mouse_down(MouseButton::Left, on_down)
                    .on_mouse_up(MouseButton::Left, move |ev, window, cx| {
                        on_up(ev, window, cx);
                    })
                    .on_mouse_up_out(MouseButton::Left, move |ev, window, cx| {
                        on_up_out(ev, window, cx);
                    })
                    .on_click(move |_, window, cx| on_click(window, cx))
            })
            .when(!enabled, |this| this.cursor_default())
            .child(
                div()
                    .when_some(scaled_w, |this, sw| {
                        this.absolute().left(px(inset_x)).top(px(inset_y)).w(px(sw))
                    })
                    .when(width.is_none(), |this| this.w_full().px(px(14.0)))
                    .h(px(scaled_h))
                    .rounded_full()
                    .overflow_hidden()
                    .backdrop_filter(Material::GlassControl.filters())
                    .bg(surface_bg)
                    .border_1()
                    .border_color(border_col)
                    .when(emphasized, |this| this.shadow_sm())
                    .when(!emphasized, |this| {
                        this.shadow(vec![glass::pill_shadow(dark)])
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().absolute().inset_0().rounded_full().bg(state_overlay))
                    .child(
                        div()
                            .text_size(px(layout::UI_BUTTON_FONT_SIZE))
                            .font_weight(if emphasized {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if emphasized {
                                accent_text
                            } else {
                                rgb(palette.primary_text_rgb)
                            })
                            .whitespace_nowrap()
                            .child(label),
                    ),
            )
    }

    fn render_close_button(
        &self,
        enabled: bool,
        palette: EditorPalette,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let d = layout::CLOSE_BUTTON_DIAMETER;
        let scaled_d = d * self.close_btn_motion.scale;
        let inset = (d - scaled_d) * 0.5;
        let surface_bg = if !enabled {
            glass::pill_tint(dark, false)
        } else if self.close_btn_motion.pressed {
            glass::pill_tint(dark, true)
        } else if self.close_btn_motion.hovered {
            glass::pill_hover_tint(dark, false)
        } else {
            glass::pill_tint(dark, false)
        };

        div()
            .id("lf-track-editor-close")
            .relative()
            .size(px(d))
            .flex_shrink_0()
            .opacity(if enabled {
                1.0
            } else {
                layout::DISABLED_OPACITY
            })
            .tooltip(build_tooltip(tr!("CLOSE")))
            .when(enabled, |this| {
                this.cursor_pointer()
                    .on_hover(cx.listener(|this, yes: &bool, _, cx| {
                        this.close_btn_motion.hovered = *yes;
                        if !*yes {
                            this.close_btn_motion.pressed = false;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.close_btn_motion.pressed = true;
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.close_btn_motion.pressed = false;
                            cx.notify();
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.close_btn_motion.pressed = false;
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_close(window, cx);
                    }))
            })
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset))
                    .size(px(scaled_d))
                    .rounded_full()
                    .overflow_hidden()
                    .backdrop_filter(Material::GlassControl.filters())
                    .bg(surface_bg)
                    .border_1()
                    .border_color(glass::rim_border(dark))
                    .shadow(vec![glass::pill_shadow(dark)])
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon("!bundled:icons/listenfree-close.svg")
                            .size(px(layout::CLOSE_GLYPH_SIZE))
                            .text_color(rgb(palette.close_glyph_rgb)),
                    ),
            )
    }

    fn render_tab_rail(
        &self,
        m: &EditorLayout,
        palette: EditorPalette,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active_tab = self.session.selected_tab();
        let tab_labels: [SharedString; 3] = [
            tr!("LF_TRACK_EDITOR_TAB_BASIC", "Basic Info").into(),
            tr!("LYRICS").into(),
            tr!("LF_TRACK_EDITOR_TAB_PROPERTIES", "File Info").into(),
        ];
        if m.tab_rail.w > layout::TAB_RAIL_WIDTH {
            let cell = (m.tab_rail.w - 10.0)/3.0;
            return div().id("lf-track-editor-horizontal-tabs").absolute()
                .left(px(m.tab_rail.x)).top(px(m.tab_rail.y)).w(px(m.tab_rail.w)).h(px(m.tab_rail.h))
                .rounded_full().bg(alert::inset(dark)).border_1().border_color(glass::rim_border(dark))
                .child(div().relative().size_full().p(px(4.0))
                    .child(div().absolute().left(px(4.0+cell*self.tab_pos.clamp(0.0,2.0)))
                        .top(px(4.0)).w(px(cell)).h(px(m.tab_rail.h-10.0))
                        .rounded_full().bg(glass::pill_tint(dark,true)).shadow(vec![glass::pill_shadow(dark)]))
                    .child(div().size_full().flex().children(EditorTab::ALL.iter().enumerate().map(|(idx,&tab)| {
                        div().id(("lf-track-editor-tab",idx as u64)).w(px(cell)).h(px(m.tab_rail.h-10.0))
                            .rounded_full().flex().items_center().justify_center().cursor_pointer()
                            .font_weight(if active_tab==tab {FontWeight::SEMIBOLD} else {FontWeight::NORMAL})
                            .text_size(px(13.0)).text_color(if active_tab==tab {alert::primary(dark)} else {alert::secondary(dark)})
                            .hover(move |d|d.bg(glass::pill_hover_tint(dark,false)))
                            .on_click(cx.listener(move |this,_,_,cx|this.select_tab(tab,cx)))
                            .child(tab_labels[idx].clone())
                    })))).into_any_element();
        }
        let active_border = if dark {
            rgba(0xffffff_64)
        } else {
            rgba(0xffffff_dc)
        };
        let hover_tint = glass::pill_hover_tint(dark, false);
        let indicator_top =
            (EditorLayout::tab_indicator_y(self.tab_pos) - layout::TAB_RAIL_BORDER_WIDTH).max(0.0);

        div()
            .id("lf-track-editor-tab-rail")
            .absolute()
            .left(px(m.tab_rail.x))
            .top(px(m.tab_rail.y))
            .w(px(m.tab_rail.w))
            .h(px(m.tab_rail.h))
            .rounded(px(layout::TAB_RAIL_RADIUS))
            .backdrop_filter(Material::GlassPill.filters())
            .bg(glass::pill_tint(dark, false))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow(vec![glass::pill_shadow(dark)])
            .overflow_y_scroll()
            .track_scroll(&self.tab_rail_scroll)
            .child(
                div()
                    .relative()
                    .w(px(
                        layout::TAB_RAIL_WIDTH - layout::TAB_RAIL_BORDER_WIDTH * 2.0
                    ))
                    .h(px(layout::TAB_RAIL_HEIGHT - layout::TAB_RAIL_BORDER_WIDTH * 2.0))
                    .child(
                        div()
                            .absolute()
                            .left(px(layout::TAB_INSET - layout::TAB_RAIL_BORDER_WIDTH))
                            .top(px(indicator_top))
                            .w(px(layout::TAB_ITEM_WIDTH))
                            .h(px(layout::TAB_INDICATOR_HEIGHT))
                            .rounded(px(layout::TAB_INDICATOR_RADIUS))
                            .overflow_hidden()
                            .backdrop_filter(Material::GlassControl.filters())
                            .bg(glass::pill_tint(dark, true))
                            .border_1()
                            .border_color(active_border)
                            .shadow_sm(),
                    )
                    .children(EditorTab::ALL.iter().enumerate().map(|(idx, &tab)| {
                        let is_selected = active_tab == tab;
                        let is_hovered = self.hovered_tab == Some(idx) && !is_selected;
                        let chars: Vec<String> =
                            tab_labels[idx].chars().map(|ch| ch.to_string()).collect();
                        let tab_top = (layout::TAB_INSET
                            + idx as f32 * layout::TAB_STEP
                            - layout::TAB_RAIL_BORDER_WIDTH)
                            .max(0.0);
                        div()
                            .id(("lf-track-editor-tab", idx as u64))
                            .absolute()
                            .left(px(layout::TAB_INSET - layout::TAB_RAIL_BORDER_WIDTH))
                            .top(px(tab_top))
                            .w(px(layout::TAB_ITEM_WIDTH))
                            .h(px(layout::TAB_INDICATOR_HEIGHT))
                            .rounded(px(layout::TAB_INDICATOR_RADIUS))
                            .when(is_hovered, |d| d.bg(hover_tint))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    this.hovered_tab = Some(idx);
                                } else if this.hovered_tab == Some(idx) {
                                    this.hovered_tab = None;
                                }
                                cx.notify();
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_tab(tab, cx);
                            }))
                            .children(chars.into_iter().map(|ch| {
                                div()
                                    .text_size(px(layout::TAB_FONT_SIZE))
                                    .line_height(px(layout::TAB_LINE_HEIGHT))
                                    .font_weight(if is_selected {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(rgb(if is_selected {
                                        if dark { 0xFF_FF_FF } else { 0x14_19_1F }
                                    } else {
                                        palette.secondary_text_rgb
                                    }))
                                    .child(ch)
                            }))
                    })),
            ).into_any_element()
    }

    fn render_editable_field(
        &self,
        label: SharedString,
        width: f32,
        input: Entity<TextInput>,
        focused: bool,
        palette: EditorPalette,
        dark: bool,
        accent_border: Rgba,
    ) -> impl IntoElement {
        div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(layout::FIELD_LABEL_GAP))
            .flex_shrink_0()
            .child(
                div()
                    .text_size(px(layout::FIELD_LABEL_FONT_SIZE))
                    .line_height(px(layout::FIELD_LABEL_LINE_HEIGHT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.secondary_text_rgb))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .overflow_hidden()
                    .child(label),
            )
            .child(
                div()
                    .w_full()
                    .h(px(layout::FIELD_INPUT_HEIGHT))
                    .rounded(px(10.0))
                    .bg(alert::inset(dark))
                    .border_1()
                    .border_color(if focused {
                        accent_border
                    } else if dark {
                        rgba(0xffffff_20)
                    } else {
                        rgba(0x000000_16)
                    })
                    .px(px(layout::FIELD_INPUT_PAD_X))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(layout::FIELD_INPUT_FONT_SIZE))
                    .line_height(px(18.0))
                    .text_color(rgb(palette.primary_text_rgb))
                    // TextInput's root is flex/intrinsic; a definite width is
                    // required by its 100%-wide TextElement. Without this wrapper
                    // GPUI lays out a near-zero width input inside the flex row.
                    .child(div().w_full().min_w(px(0.)).child(input)),
            )
    }

    fn render_property_field(
        label: SharedString,
        value: SharedString,
        width: f32,
        palette: EditorPalette,
        dark: bool,
    ) -> impl IntoElement {
        div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(layout::FIELD_LABEL_GAP))
            .flex_shrink_0()
            .child(
                div()
                    .text_size(px(layout::FIELD_LABEL_FONT_SIZE))
                    .line_height(px(layout::FIELD_LABEL_LINE_HEIGHT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.secondary_text_rgb))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .overflow_hidden()
                    .child(label),
            )
            .child(
                div()
                    .w_full()
                    .h(px(layout::FIELD_INPUT_HEIGHT))
                    .rounded(px(10.0))
                    .bg(alert::inset(dark))
                    .border_1()
                    .border_color(if dark {
                        rgba(0xffffff_18)
                    } else {
                        rgba(0x000000_12)
                    })
                    .px(px(layout::FIELD_INPUT_PAD_X))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(layout::FIELD_INPUT_FONT_SIZE))
                            .text_color(rgb(palette.secondary_text_rgb))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .overflow_hidden()
                            .child(value),
                    ),
            )
    }

    fn render_basic_page(
        &self,
        m: &EditorLayout,
        palette: EditorPalette,
        dark: bool,
        accent: (Rgba, Rgba),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caps = self.session.capabilities();
        let search_enabled = self.session.is_open() && caps.search_metadata;
        let search_hint: SharedString = if caps.search_metadata {
            tr!(
                "LF_TRACK_EDITOR_SEARCH_HINT",
                "Find song version, preview before applying"
            )
            .into()
        } else {
            tr!(
                "LF_TRACK_EDITOR_SEARCH_UNAVAILABLE",
                "Metadata search is not wired in this build"
            )
            .into()
        };

        let labels: [SharedString; 10] = [
            tr!("LF_TRACK_EDITOR_FIELD_TITLE", "Title").into(),
            tr!("LF_TRACK_EDITOR_FIELD_ARTIST", "Artist").into(),
            tr!("LF_TRACK_EDITOR_FIELD_ALBUM", "Album").into(),
            tr!("LF_TRACK_EDITOR_FIELD_GENRE", "Genre").into(),
            tr!("LF_TRACK_EDITOR_FIELD_YEAR", "Year").into(),
            SharedString::new_static("Track"),
            SharedString::new_static("Disc"),
            tr!("LF_TRACK_EDITOR_FIELD_ALBUM_ARTIST", "Album Artist").into(),
            tr!("LF_TRACK_EDITOR_FIELD_COMPOSER", "Composer").into(),
            tr!("LF_TRACK_EDITOR_FIELD_COMMENT", "Comment").into(),
        ];

        let mut rows_el = div()
            .w_full()
            .p(px(layout::CONTENT_PADDING))
            .flex()
            .flex_col()
            .gap(px(layout::CONTENT_ROW_SPACING))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(layout::CONTENT_COL_GAP))
                    .child(Self::render_ui_button(
                        "lf-track-editor-search-metadata",
                        tr!("LF_TRACK_EDITOR_SEARCH_METADATA", "Search Metadata").into(),
                        None,
                        layout::SEARCH_BUTTON_HEIGHT,
                        false,
                        search_enabled,
                        &self.search_btn_motion,
                        palette,
                        dark,
                        accent,
                        if search_enabled {
                            None
                        } else {
                            Some(search_hint.clone())
                        },
                        cx.listener(|this, yes: &bool, _, cx| {
                            this.search_btn_motion.hovered = *yes;
                            if !*yes {
                                this.search_btn_motion.pressed = false;
                            }
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.search_btn_motion.pressed = true;
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.search_btn_motion.pressed = false;
                            cx.notify();
                        }),
                        {
                            let weak = cx.entity().downgrade();
                            move |window, cx| {
                                if let Some(entity) = weak.upgrade() {
                                    entity.update(cx, |this, cx| {
                                        this.request_search_metadata(window, cx);
                                    });
                                }
                            }
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(layout::SEARCH_HINT_FONT_SIZE))
                            .text_color(rgb(palette.secondary_text_rgb))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .overflow_hidden()
                            .child(search_hint),
                    ),
            );

        if m.single_column {
            for idx in 0..10 {
                rows_el = rows_el.child(self.render_editable_field(
                    labels[idx].clone(),
                    m.full_field_w,
                    self.basic_inputs[idx].clone(),
                    self.basic_focus_handles[idx].is_focused(window),
                    palette,
                    dark,
                    accent.0,
                ));
            }
        } else {
            for pair in 0..5 {
                let left = pair * 2;
                let right = left + 1;
                rows_el = rows_el.child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(px(layout::CONTENT_COL_GAP))
                        .child(self.render_editable_field(
                            labels[left].clone(),
                            m.field_w,
                            self.basic_inputs[left].clone(),
                            self.basic_focus_handles[left].is_focused(window),
                            palette,
                            dark,
                            accent.0,
                        ))
                        .child(self.render_editable_field(
                            labels[right].clone(),
                            m.field_w,
                            self.basic_inputs[right].clone(),
                            self.basic_focus_handles[right].is_focused(window),
                            palette,
                            dark,
                            accent.0,
                        )),
                );
            }
        }

        div()
            .id("lf-track-editor-page-basic")
            .w(px(m.content.w))
            .h(px(m.content.h))
            .flex_shrink_0()
            .overflow_y_scroll()
            .track_scroll(&self.basic_scroll)
            .child(rows_el)
    }

    fn render_lyrics_page(
        &self,
        m: &EditorLayout,
        palette: EditorPalette,
        dark: bool,
        accent: (Rgba, Rgba),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caps = self.session.capabilities();
        let match_enabled = self.session.is_open() && caps.match_lyrics;
        let match_tooltip = if match_enabled {
            None
        } else {
            Some(
                tr!(
                    "LF_TRACK_EDITOR_MATCH_UNAVAILABLE",
                    "Lyrics matching is not wired in this build"
                )
                .into(),
            )
        };

        let text_hsla: Hsla = palette::IntoColor::into_color(rgb(palette.primary_text_rgb));
        self.lyrics_editor.update(cx, |editor, _| {
            editor.set_style_colors(palette.selection_rgba, Some(text_hsla));
        });
        let lyrics_focused = self.lyrics_editor.read(cx).focus_handle().is_focused(window);

        div()
            .id("lf-track-editor-page-lyrics")
            .relative()
            .w(px(m.content.w))
            .h(px(m.content.h))
            .flex_shrink_0()
            .child(
                div()
                    .absolute()
                    .left(px(layout::LYRICS_HEADER_X))
                    .top(px(layout::LYRICS_HEADER_Y))
                    .text_size(px(layout::LYRICS_HEADER_FONT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.primary_text_rgb))
                    .whitespace_nowrap()
                    .child(tr!(
                        "LF_TRACK_EDITOR_LYRICS_TITLE",
                        "Current Lyrics · Editable"
                    )),
            )
            .child(
                div()
                    .absolute()
                    .right(px(layout::LYRICS_MATCH_RIGHT_MARGIN))
                    .top(px(layout::LYRICS_MATCH_Y))
                    .child(Self::render_ui_button(
                        "lf-track-editor-match-lyrics",
                        tr!("LF_TRACK_EDITOR_MATCH_LYRICS", "Match Lyrics").into(),
                        None,
                        layout::LYRICS_MATCH_HEIGHT,
                        false,
                        match_enabled,
                        &self.match_btn_motion,
                        palette,
                        dark,
                        accent,
                        match_tooltip,
                        cx.listener(|this, yes: &bool, _, cx| {
                            this.match_btn_motion.hovered = *yes;
                            if !*yes {
                                this.match_btn_motion.pressed = false;
                            }
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.match_btn_motion.pressed = true;
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.match_btn_motion.pressed = false;
                            cx.notify();
                        }),
                        {
                            let weak = cx.entity().downgrade();
                            move |window, cx| {
                                if let Some(entity) = weak.upgrade() {
                                    entity.update(cx, |this, cx| {
                                        this.request_match_lyrics(window, cx);
                                    });
                                }
                            }
                        },
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(layout::LYRICS_BOX_X))
                    .top(px(layout::LYRICS_BOX_Y))
                    .w(px(m.lyrics_box_w))
                    .h(px(m.lyrics_box_h))
                    .rounded(px(layout::LYRICS_BOX_RADIUS))
                    .bg(if dark {
                        rgba(0x0b0f14_4a)
                    } else {
                        rgba(0xffffff_9c)
                    })
                    .border_1()
                    .border_color(if lyrics_focused {
                        accent.0
                    } else if dark {
                        rgba(0xffffff_20)
                    } else {
                        rgba(0x000000_16)
                    })
                    .p(px(layout::LYRICS_BOX_INNER_MARGIN))
                    .overflow_hidden()
                    .text_size(px(layout::LYRICS_FONT_SIZE))
                    .line_height(px(layout::LYRICS_LINE_HEIGHT))
                    .text_color(rgb(palette.primary_text_rgb))
                    .child(self.lyrics_editor.clone()),
            )
    }

    fn render_properties_page(
        &self,
        m: &EditorLayout,
        props: &TrackFileProperties,
        path: &str,
        palette: EditorPalette,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let unknown: SharedString = tr!("LF_TRACK_EDITOR_UNKNOWN", "Unknown").into();
        let channel_suffix: SharedString = tr!("LF_TRACK_EDITOR_CHANNEL_SUFFIX", " ch").into();
        let formatted = FormattedFileProperties::from_properties(
            props,
            unknown.as_ref(),
            channel_suffix.as_ref(),
        );

        let pairs: [(SharedString, SharedString); 4] = [
            (
                tr!("LF_TRACK_EDITOR_PROP_FORMAT", "Format").into(),
                formatted.format.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_BITRATE", "Bitrate").into(),
                formatted.bitrate.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_SAMPLE_RATE", "Sample Rate").into(),
                formatted.sample_rate.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_BIT_DEPTH", "Bit Depth").into(),
                formatted.bit_depth.into(),
            ),
        ];
        let pairs_b: [(SharedString, SharedString); 4] = [
            (
                tr!("LF_TRACK_EDITOR_PROP_CHANNELS", "Channels").into(),
                formatted.channels.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_FILE_SIZE", "File Size").into(),
                formatted.file_size.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_DURATION", "Duration").into(),
                formatted.duration.into(),
            ),
            (
                tr!("LF_TRACK_EDITOR_PROP_MODIFIED", "Modified").into(),
                formatted.modified.into(),
            ),
        ];

        let mut all_items: Vec<(SharedString, SharedString)> = Vec::with_capacity(8);
        all_items.extend(pairs);
        all_items.extend(pairs_b);

        let sec_hsla: Hsla = palette::IntoColor::into_color(rgb(palette.secondary_text_rgb));
        self.path_field.update(cx, |editor, _| {
            editor.set_style_colors(palette.selection_rgba, Some(sec_hsla));
        });

        let mut rows_el = div()
            .w_full()
            .p(px(layout::CONTENT_PADDING))
            .flex()
            .flex_col()
            .gap(px(layout::CONTENT_ROW_SPACING));

        if m.single_column {
            for (label, value) in all_items {
                rows_el = rows_el.child(Self::render_property_field(
                    label,
                    value,
                    m.full_field_w,
                    palette,
                    dark,
                ));
            }
        } else {
            for chunk in all_items.chunks(2) {
                rows_el = rows_el.child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(px(layout::CONTENT_COL_GAP))
                        .child(Self::render_property_field(
                            chunk[0].0.clone(),
                            chunk[0].1.clone(),
                            m.field_w,
                            palette,
                            dark,
                        ))
                        .child(Self::render_property_field(
                            chunk[1].0.clone(),
                            chunk[1].1.clone(),
                            m.field_w,
                            palette,
                            dark,
                        )),
                );
            }
        }

        // Full-width read-only selectable path row (MusicEditorDialog.qml:426).
        rows_el = rows_el.child(
            div()
                .w(px(m.full_field_w))
                .flex()
                .flex_col()
                .gap(px(layout::FIELD_LABEL_GAP))
                .flex_shrink_0()
                .id("lf-track-editor-path-tooltip")
                .tooltip(build_tooltip(SharedString::from(path.to_owned())))
                .child(
                    div()
                        .text_size(px(layout::FIELD_LABEL_FONT_SIZE))
                        .line_height(px(layout::FIELD_LABEL_LINE_HEIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.secondary_text_rgb))
                        .child(tr!("LF_TRACK_EDITOR_PROP_PATH", "File Path")),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(layout::FIELD_INPUT_HEIGHT))
                        .rounded(px(layout::FIELD_INPUT_RADIUS))
                        .bg(if dark {
                            rgba(0x0b0f14_30)
                        } else {
                            rgba(0x000000_08)
                        })
                        .border_1()
                        .border_color(if dark {
                            rgba(0xffffff_18)
                        } else {
                            rgba(0x000000_12)
                        })
                        .px(px(layout::FIELD_INPUT_PAD_X))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .text_size(px(layout::FIELD_INPUT_FONT_SIZE))
                        .text_color(rgb(palette.secondary_text_rgb))
                        .child(self.path_field.clone()),
                ),
        );

        div()
            .id("lf-track-editor-page-properties")
            .w(px(m.content.w))
            .h(px(m.content.h))
            .flex_shrink_0()
            .overflow_y_scroll()
            .track_scroll(&self.properties_scroll)
            .child(rows_el)
    }
}

impl Render for TrackEditorDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.effective_dark_mode(cx);
        let palette = EditorPalette::for_dark_mode(dark);
        let reduce = self.effective_reduce_motion(cx);
        let animating = self.advance_animations(palette, reduce);

        if !EditorLayout::is_visible(self.session.is_open(), self.dialog_opacity) {
            if !self.session.is_open() {
                self.session.finish_exit_animation();
            }
            return div().into_any_element();
        }

        let Some((draft_ref, props_ref)) = self.session.display_draft_and_props() else {
            return div().into_any_element();
        };
        let draft = draft_ref.clone();
        let props = props_ref.clone();

        if animating {
            window.request_animation_frame();
        }

        // Mark modal active for this window so global shortcuts stay suppressed
        // while the track editor overlay is mounted.
        if let Some(modal_active) = cx.try_global::<ModalActive>() {
            let window_id = window.window_handle().window_id();
            let mut active = modal_active.0.lock().unwrap_or_else(|e| e.into_inner());
            if !active.contains(&window_id) {
                active.push(window_id);
            }
        }

        if self.pending_focus_capture && self.session.is_open() {
            self.pending_focus_capture = false;
            match self.session.selected_tab() {
                EditorTab::Basic => self.basic_focus_handles[0].focus(window, cx),
                EditorTab::Lyrics => self.lyrics_editor.read(cx).focus_handle().focus(window, cx),
                EditorTab::Properties => self.dialog_focus.focus(window, cx),
            }
        }

        let vp = window.viewport_size();
        let m = EditorLayout::compute_sheet(vp.width.into(), vp.height.into());
        let scaled = m.scaled_dialog_rect(self.dialog_scale);

        let fallback_title: SharedString = tr!("UNKNOWN_TRACK").into();
        let fallback_artist: SharedString = tr!("UNKNOWN_ARTIST").into();
        let header_title: SharedString = draft
            .header_title(fallback_title.as_ref())
            .to_owned()
            .into();
        let header_artist: SharedString = draft
            .header_artist(fallback_artist.as_ref())
            .to_owned()
            .into();

        let caps = self.session.capabilities();
        let save_enabled = self.session.is_open() && caps.save && !self.session.is_saving();
        let save_tooltip: Option<SharedString> = if self.session.is_saving() {
            Some(tr!("LF_TRACK_EDITOR_SAVING", "Saving...").into())
        } else if !caps.save {
            Some(
                tr!(
                    "LF_TRACK_EDITOR_SAVE_UNAVAILABLE",
                    "This file format, permissions or path do not support safe tag saving"
                )
                .into(),
            )
        } else {
            None
        };
        let error_message = match self.session.save_state() {
            EditorSaveState::Failed { message } => Some(SharedString::from(message.clone())),
            _ => None,
        };

        let accent=alert::primary_button(dark);

        let basic_page = self
            .render_basic_page(&m, palette, dark, accent, window, cx)
            .into_any_element();
        let lyrics_page = self
            .render_lyrics_page(&m, palette, dark, accent, window, cx)
            .into_any_element();
        let properties_page = self
            .render_properties_page(&m, &props, &draft.track_path, palette, dark, cx)
            .into_any_element();

        let save_button = Self::render_ui_button(
            "lf-track-editor-save",
            tr!("LF_TRACK_EDITOR_SAVE", "Save").into(),
            Some(layout::SAVE_BUTTON_WIDTH),
            layout::SAVE_BUTTON_HEIGHT,
            true,
            save_enabled,
            &self.save_btn_motion,
            palette,
            dark,
            accent,
            save_tooltip,
            cx.listener(|this, yes: &bool, _, cx| {
                this.save_btn_motion.hovered = *yes;
                if !*yes {
                    this.save_btn_motion.pressed = false;
                }
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.save_btn_motion.pressed = true;
                cx.notify();
            }),
            cx.listener(|this, _, _, cx| {
                this.save_btn_motion.pressed = false;
                cx.notify();
            }),
            {
                let weak = cx.entity().downgrade();
                move |window, cx| {
                    if let Some(entity) = weak.upgrade() {
                        entity.update(cx, |this, cx| {
                            this.request_save(window, cx);
                        });
                    }
                }
            },
        );
        let close_button = self
            .render_close_button(
                self.session.is_open() && !self.session.is_saving(),
                palette,
                dark,
                cx,
            )
            .into_any_element();

        let dialog_surface = div()
            .id("lf-track-editor-surface")
            .occlude()
            .absolute()
            .left(px(scaled.x))
            .top(px(scaled.y))
            .w(px(scaled.w))
            .h(px(scaled.h))
            .rounded(px(alert::RADIUS))
            .backdrop_filter(Material::Sheet.filters())
            .bg(alert::surface(dark))
            .border_1()
            .border_color(glass::rim_border(dark))
            .shadow_lg()
            .overflow_hidden()
            .key_context("MusicEditorDialog")
            .track_focus(&self.dialog_focus)
            .role(gpui::Role::Dialog)
            .on_any_mouse_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_scroll_wheel(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_action(cx.listener(|this, _: &CloseModal, window, cx| {
                this.request_close(window, cx);
            }))
            .on_key_down(cx.listener(Self::handle_dialog_key_down))
            .child(self.render_cover(&draft, palette, dark))
            .child(
                div()
                    .absolute()
                    .left(px(m.header_text.x))
                    .top(px(m.header_text.y))
                    .w(px(m.header_text.w))
                    .flex()
                    .flex_col()
                    .gap(px(layout::HEADER_TEXT_SPACING))
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(layout::TITLE_FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.primary_text_rgb))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .overflow_hidden()
                            .child(header_title),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(layout::ARTIST_FONT_SIZE))
                            .text_color(rgb(palette.secondary_text_rgb))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .overflow_hidden()
                            .child(header_artist),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .right(px(layout::ACTIONS_RIGHT_MARGIN))
                    .top(px(layout::ACTIONS_Y))
                    .flex()
                    .items_center()
                    .gap(px(layout::ACTIONS_SPACING))
                    .child(save_button)
                    .child(close_button),
            )
            .child(self.render_tab_rail(&m, palette, dark, cx))
            .child(
                div()
                    .id("lf-track-editor-content")
                    .absolute()
                    .left(px(m.content.x))
                    .top(px(m.content.y))
                    .w(px(m.content.w))
                    .h(px(m.content.h))
                    .rounded(px(layout::CONTENT_RADIUS))
                    .bg(alert::inset(dark))
                    .border_1()
                    .border_color(if dark {
                        rgba(0xffffff_22)
                    } else {
                        rgba(0xffffff_b2)
                    })
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .left(px(m.content_strip_offset_x(self.tab_pos)))
                            .w(px(m.content.w * 3.0))
                            .h(px(m.content.h))
                            .flex()
                            .flex_row()
                            .child(basic_page)
                            .child(lyrics_page)
                            .child(properties_page),
                    ),
            )
            .when_some(error_message, |this, msg| {
                this.child(
                    div()
                        .id("lf-track-editor-save-error")
                        .absolute()
                        .left(px(m.content.x))
                        .top(px(m.content.y + m.content.h + layout::ERROR_BANNER_TOP_GAP))
                        .w(px(m.content.w))
                        .h(px(layout::ERROR_BANNER_HEIGHT))
                        .px(px(10.0))
                        .rounded(px(6.0))
                        .bg(rgba(palette.error_bg_rgba))
                        .border_1()
                        .border_color(rgba(palette.error_border_rgba))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .tooltip(build_tooltip(msg.clone()))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(11.0))
                                .text_color(rgb(palette.error_text_rgb))
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .overflow_hidden()
                                .child(msg),
                        ),
                )
            });

        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(deferred(
                div()
                    .id("lf-track-editor-backdrop")
                    .occlude()
                    .relative()
                    .w(vp.width)
                    .h(vp.height)
                    .opacity(self.dialog_opacity.clamp(0.0, 1.0))
                    .bg(alert::scrim(dark))
                    .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.request_close(window, cx);
                    }))
                    .on_scroll_wheel(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(dialog_surface),
            ))
            .into_any_element()
    }
}
