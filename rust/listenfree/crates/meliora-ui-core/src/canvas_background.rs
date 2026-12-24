//! Original GlobalBackground.qml Color layer, mask, and AppTheme canvas palette.
//! Theme of settings/dialog/Now Playing remains independent. No fake artwork,
//! image, video or Wallpaper backend. Their source modes are retained in schema.
use crate::theme::Theme;
use gpui::{App, AppContext, Global, Rgba, rgb, rgba};
use meliora_settings::{SettingsGlobal, interface::BackgroundMode};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spec {
    mode: BackgroundMode,
    color: u32,
    mask: u8,
    theme_dark: bool,
    reduced: bool,
}
impl Spec {
    fn from_app(cx: &App) -> Self {
        let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        let bg = cx.global::<Theme>().background_primary;
        Self {
            mode: s.background_mode,
            color: s.background_color_rgba,
            mask: s.background_mask.min(100),
            theme_dark: 0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5,
            reduced: s.reduced_motion,
        }
    }
}
#[derive(Clone)]
struct CanvasBackground {
    spec: Spec,
    projected: Option<Theme>,
}
impl Global for CanvasBackground {}

/// Install after the actual settings and theme globals exist. Only the canvas
/// view receives the projected palette; ordinary settings, menus and media
/// detail continue using their actual base theme.
pub fn setup(cx: &mut App) {
    sync(cx, true);
    let s = cx.global::<SettingsGlobal>().model.clone();
    cx.observe(&s, |_, cx| sync(cx, false)).detach();
    cx.observe_global::<Theme>(|cx| sync(cx, true)).detach();
}
fn sync(cx: &mut App, force: bool) {
    let spec = Spec::from_app(cx);
    if !force
        && cx
            .try_global::<CanvasBackground>()
            .is_some_and(|old| old.spec == spec)
    {
        return;
    }
    let projected =
        (spec.mode == BackgroundMode::Color).then(|| project(cx.global::<Theme>(), spec));
    cx.set_global(CanvasBackground { spec, projected });
    cx.refresh_windows();
}
fn regular_canvas(cx: &App) -> bool {
    let Some(models) = cx.try_global::<crate::models::Models>() else { return true; };
    if *models.immersive.read(cx) { return false; }
    let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
    !(s.album_layout == meliora_settings::interface::AlbumLayout::Mosaic
        && models.switcher_model.read(cx).current() == crate::navigation::ViewSwitchMessage::Albums)
}
pub fn active(cx: &App) -> bool {
    regular_canvas(cx) && cx.try_global::<CanvasBackground>()
        .is_some_and(|v| v.projected.is_some())
}
pub fn theme(cx: &App) -> &Theme {
    if !regular_canvas(cx) { return cx.global::<Theme>(); }
    cx.try_global::<CanvasBackground>()
        .and_then(|v| v.projected.as_ref())
        .unwrap_or_else(|| cx.global::<Theme>())
}
pub fn is_dark_canvas(cx: &App) -> bool {
    if let Some(state) = cx
        .try_global::<CanvasBackground>()
        .filter(|v| regular_canvas(cx) && v.projected.is_some())
    {
        canvas_dark(composite(
            state.spec.color,
            state.spec.mask,
            state.spec.theme_dark,
        ))
    } else {
        let bg = cx.global::<Theme>().background_primary;
        0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
    }
}
pub fn sidebar_tint(cx: &App) -> Option<Rgba> {
    cx.try_global::<CanvasBackground>()
        .filter(|v| regular_canvas(cx) && v.projected.is_some())
        .map(|v| {
            if v.spec.theme_dark {
                rgba(0x141c241f)
            } else {
                rgba(0xffffff24)
            }
        })
}
fn project(base: &Theme, spec: Spec) -> Theme {
    let mut t = base.clone();
    let pixel = composite(spec.color, spec.mask, spec.theme_dark);
    let dark = canvas_dark(pixel);
    // Original AppTheme bits. All canvas backgrounds stay transparent over the
    // real shared root layer, not duplicate opaque colored quads per page.
    t.background_primary = rgba(0x00000000);
    t.background_secondary = if spec.theme_dark {
        rgba(0x141c241f)
    } else {
        rgba(0xffffff24)
    };
    t.background_tertiary = if dark {
        rgba(0xffffff28)
    } else {
        rgba(0xffffff50)
    };
    t.text = rgb(if dark { 0xf9fbff } else { 0x20262b }).into();
    t.text_secondary = rgb(if dark { 0xd4dce5 } else { 0x4e5864 }).into();
    t.text_disabled = if dark {
        rgba(0xd4dce57a)
    } else {
        rgba(0x4e58647a)
    };
    t.border_color = if dark {
        rgba(0xffffff22)
    } else {
        rgba(0x28384720)
    };
    t.nav_button_hover = if dark {
        rgba(0xffffff10)
    } else {
        rgba(0xffffff18)
    };
    t.nav_button_active = if dark {
        rgba(0xffffff26)
    } else {
        rgba(0xffffff38)
    };
    t.nav_button_pressed = if dark {
        rgba(0xffffff38)
    } else {
        rgba(0xffffff50)
    };
    t.queue_item_hover = if dark {
        rgba(0xffffff12)
    } else {
        rgba(0xffffff24)
    };
    t.queue_item_active = if dark {
        rgba(0xffffff28)
    } else {
        rgba(0xffffff50)
    };
    t.queue_item_selected = t.queue_item_active;
    t.queue_item_current = t.queue_item_active;
    t
}
/// Qt Color rectangle over pageBackground, then the black global mask. Rounded
/// at the final 8-bit display pixel; the saved alpha byte is never altered.
fn composite(color: u32, mask: u8, dark_theme: bool) -> u32 {
    let c = color.to_be_bytes();
    let base = if dark_theme {
        [0x17, 0x1d, 0x23]
    } else {
        [0xf5, 0xf6, 0xf8]
    };
    let a = f64::from(c[3]) / 255.;
    let m = 1. - f64::from(mask.min(100)) / 100.;
    let f = |i: usize| {
        (((f64::from(c[i]) * a + f64::from(base[i]) * (1. - a)) * m)
            .round()
            .clamp(0., 255.)) as u8
    };
    u32::from_be_bytes([0, f(0), f(1), f(2)])
}
fn canvas_dark(pixel: u32) -> bool {
    let [_, r, g, b] = pixel.to_be_bytes();
    let f = |x: u8| (f64::from(x) / 255.).powf(2.2);
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b) < 0.28
}
fn interpolate(a: u32, b: u32, t: f64) -> u32 {
    let a = a.to_be_bytes();
    let b = b.to_be_bytes();
    u32::from_be_bytes(std::array::from_fn(|i| {
        (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t.clamp(0., 1.)).round() as u8
    }))
}
/// QML ColorAnimation duration 150ms. Only the one root-color layer is animated,
/// never a layer per child. User reduced motion snaps immediately; idle stops.
#[derive(Default)]
pub struct ColorTransition {
    from: u32,
    to: u32,
    started: Option<Instant>,
    has_color: bool,
}
impl ColorTransition {
    pub fn sample(&mut self, cx: &App, now: Instant) -> (Option<Rgba>, bool) {
        let Some(s) = cx
            .try_global::<CanvasBackground>()
            .filter(|v| v.projected.is_some())
            .map(|v| v.spec)
        else {
            self.has_color = false;
            self.started = None;
            return (None, false);
        };
        let current = if let Some(start) = self.started {
            interpolate(
                self.from,
                self.to,
                now.saturating_duration_since(start).as_secs_f64() / 0.150,
            )
        } else {
            self.to
        };
        if !self.has_color || s.reduced {
            self.from = s.color;
            self.to = s.color;
            self.started = None;
            self.has_color = true;
        } else if self.to != s.color {
            self.from = current;
            self.to = s.color;
            self.started = Some(now);
        }
        let (color, running) = match self.started {
            Some(start) => {
                let t = now.saturating_duration_since(start).as_secs_f64() / 0.150;
                if t >= 1. {
                    self.started = None;
                    (self.to, false)
                } else {
                    (interpolate(self.from, self.to, t), true)
                }
            }
            None => (self.to, false),
        };
        (
            Some(rgb(composite(color, s.mask, s.theme_dark)).into()),
            running,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_color_alpha_mask_and_contrast() {
        assert_eq!(composite(0xc8bad9ff, 0, false), 0xc8bad9);
        assert_eq!(composite(0x11223300, 0, false), 0xf5f6f8);
        assert_eq!(composite(0x11223300, 0, true), 0x171d23);
        assert_eq!(composite(0xffffffff, 100, false), 0);
        assert_eq!(composite(0xff000080, 0, false), 0xfa7b7c);
        assert_eq!(composite(0xff0000ff, 50, false), 0x800000);
        assert!(canvas_dark(0));
        assert!(!canvas_dark(0xffffff));
    }
    #[test]
    fn interpolates_all_rgba_channels_exact_endpoints() {
        assert_eq!(interpolate(0, 0xffffffff, 0.), 0);
        assert_eq!(interpolate(0, 0xffffffff, 1.), 0xffffffff);
        assert_eq!(interpolate(0, 0xffffffff, 0.5), 0x80808080);
    }
}
