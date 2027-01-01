//! Original GlobalBackground.qml Color layer, mask, and AppTheme canvas palette.
//! Theme of settings/dialog/Now Playing remains independent. Color and actual
//! AutoCover share one projected canvas palette; absent art falls back to base.
use crate::theme::Theme;
use crate::util::{CoverPalette, cover_palette_from_rgb};
use gpui::{App, Context, Global, Pixels, Point, Rgba, Subscription, rgb, rgba};
use meliora_settings::{
    SettingsGlobal,
    interface::{BackgroundMode, ControlAccentStyle},
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spec {
    mode: BackgroundMode,
    color: u32,
    mask: u8,
    theme_dark: bool,
    reduced: bool,
    control_accent: ControlAccentStyle,
}
pub fn is_dark_theme(cx: &App) -> bool {
    let bg = cx.global::<Theme>().background_primary;
    0.2126 * bg.red + 0.7152 * bg.green + 0.0722 * bg.blue < 0.5
}

impl Spec {
    fn from_app(cx: &App) -> Self {
        let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
        Self {
            mode: s.background_mode,
            color: s.background_color_rgba,
            mask: s.background_mask.min(100),
            theme_dark: is_dark_theme(cx),
            reduced: s.reduced_motion,
            control_accent: s.control_accent_style,
        }
    }
}
#[derive(Clone)]
struct CanvasBackground {
    spec: Spec,
    projected: Option<Theme>,
    glass: Option<Theme>,
    accented_base: Option<Theme>,
    // Representative RGB from the actual current, ready artwork frame only.
    artwork_rgb: Option<u32>,
    // Perceptual Oklch theme palette extracted from global background (AutoCover/Image/Video/Wallpaper).
    cover_palette: Option<CoverPalette>,
    // Perceptual Oklch theme palette extracted from the currently playing track cover.
    track_palette: Option<CoverPalette>,
}
impl Global for CanvasBackground {}

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba::new(
        a.red + (b.red - a.red) * t,
        a.green + (b.green - a.green) * t,
        a.blue + (b.blue - a.blue) * t,
        a.alpha + (b.alpha - a.alpha) * t,
    )
}

fn apply_palette_accents(theme: &mut Theme, palette: CoverPalette, dark: bool) {
    let accent = if dark {
        palette.accent_dark
    } else {
        palette.accent_light
    };
    let btn_bg = if dark {
        mix_rgba(palette.accent_light, palette.accent_dark, 0.42)
    } else {
        palette.accent_light
    };
    let lum = 0.2126 * btn_bg.red + 0.7152 * btn_bg.green + 0.0722 * btn_bg.blue;
    let btn_text: Rgba = rgb(if lum > 0.56 { 0x11151c } else { 0xffffff }).into();

    theme.button_primary = btn_bg;
    theme.button_primary_hover = mix_rgba(btn_bg, Rgba::new(1.0, 1.0, 1.0, 1.0), 0.12);
    theme.button_primary_active = mix_rgba(btn_bg, Rgba::new(0.0, 0.0, 0.0, 1.0), 0.14);
    theme.button_primary_border = mix_rgba(btn_bg, Rgba::new(1.0, 1.0, 1.0, 1.0), 0.16);
    theme.button_primary_border_hover = mix_rgba(btn_bg, Rgba::new(1.0, 1.0, 1.0, 1.0), 0.24);
    theme.button_primary_border_active = mix_rgba(btn_bg, Rgba::new(0.0, 0.0, 0.0, 1.0), 0.08);
    theme.button_primary_text = btn_text;
    theme.slider_foreground = accent;
    theme.playback_button_toggled = accent;
    theme.text_link = accent;
    theme.text_input_selection=Rgba::new(accent.red,accent.green,accent.blue,if dark {0.28} else {0.18});
    theme.text_highlight_background=Rgba::new(accent.red,accent.green,accent.blue,if dark {0.19} else {0.12});
    theme.liked_song = accent;
    theme.eq_curve = accent;
    theme.eq_curve_fill = Rgba::new(accent.red, accent.green, accent.blue, if dark { 0.20 } else { 0.16 });
    theme.eq_band_curve = mix_rgba(accent, Rgba::new(1.0, 1.0, 1.0, 1.0), if dark { 0.22 } else { 0.10 });
    theme.eq_dot_selected = accent;
    theme.eq_spectrum_post = Rgba::new(accent.red, accent.green, accent.blue, if dark { 0.16 } else { 0.17 });
    theme.eq_spectrum_edge = Rgba::new(accent.red, accent.green, accent.blue, 0.62);
}

fn resolved_canvas_palette(
    spec: Spec,
    cover_palette: Option<CoverPalette>,
    track_palette: Option<CoverPalette>,
) -> Option<CoverPalette> {
    if spec.mode == BackgroundMode::Color {
        let rgb24 = composite(spec.color, 0, spec.theme_dark);
        return Some(cover_palette_from_rgb(rgb24));
    }
    cover_palette.or(track_palette)
}

fn resolved_track_palette(
    spec: Spec,
    cover_palette: Option<CoverPalette>,
    track_palette: Option<CoverPalette>,
) -> Option<CoverPalette> {
    track_palette.or(cover_palette).or_else(|| {
        (spec.mode == BackgroundMode::Color)
            .then(|| cover_palette_from_rgb(composite(spec.color, 0, spec.theme_dark)))
    })
}

fn apply_monochrome_accents(theme: &mut Theme, dark: bool) {
    let (accent, btn_bg, btn_hover, btn_active, btn_border, btn_text): (
        Rgba,
        Rgba,
        Rgba,
        Rgba,
        Rgba,
        Rgba,
    ) = if dark {
        (
            rgb(0xf4f6f8).into(),
            rgb(0xf2f4f7).into(),
            rgb(0xffffff).into(),
            rgb(0xdbe0e6).into(),
            rgba(0xffffff70),
            rgb(0x11151c).into(),
        )
    } else {
        (
            rgb(0x181c22).into(),
            rgb(0x1c2128).into(),
            rgb(0x2e3540).into(),
            rgb(0x0f1217).into(),
            rgba(0x00000038),
            rgb(0xffffff).into(),
        )
    };
    theme.button_primary = btn_bg;
    theme.button_primary_hover = btn_hover;
    theme.button_primary_active = btn_active;
    theme.button_primary_border = btn_border;
    theme.button_primary_border_hover = btn_border;
    theme.button_primary_border_active = btn_border;
    theme.button_primary_text = btn_text;
    theme.slider_foreground = accent;
    theme.playback_button_toggled = accent;
    theme.text_link = accent;
    theme.text_input_selection=Rgba::new(accent.red,accent.green,accent.blue,if dark {0.28} else {0.18});
    theme.text_highlight_background=Rgba::new(accent.red,accent.green,accent.blue,if dark {0.19} else {0.12});
    theme.liked_song = accent;
    theme.eq_curve = accent;
    theme.eq_curve_fill = Rgba::new(accent.red, accent.green, accent.blue, if dark { 0.16 } else { 0.12 });
    theme.eq_band_curve = accent;
    theme.eq_dot_selected = accent;
    theme.eq_spectrum_post = Rgba::new(accent.red, accent.green, accent.blue, if dark { 0.14 } else { 0.12 });
    theme.eq_spectrum_edge = Rgba::new(accent.red, accent.green, accent.blue, if dark { 0.56 } else { 0.48 });
}

/// Returns true when the user chose monochrome (black/white) control accents.
pub fn control_accent_is_monochrome(cx: &App) -> bool {
    cx.try_global::<CanvasBackground>()
        .map(|s| s.spec.control_accent == ControlAccentStyle::Monochrome)
        .unwrap_or_else(|| {
            cx.try_global::<SettingsGlobal>()
                .is_some_and(|g| g.model.read(cx).interface.control_accent_style == ControlAccentStyle::Monochrome)
        })
}

/// Active control accent color: crisp monochrome when `control_accent_style == Monochrome`,
/// otherwise derived from the playing album cover (or custom solid color background).
pub fn theme_accent(cx: &App, dark: bool) -> Rgba {
    if control_accent_is_monochrome(cx) {
        return rgb(if dark { 0xf4f6f8 } else { 0x181c22 }).into();
    }
    if let Some(state) = cx.try_global::<CanvasBackground>()
        && let Some(p) = resolved_track_palette(state.spec, state.cover_palette, state.track_palette)
    {
        return if dark { p.accent_dark } else { p.accent_light };
    }
    rgb(if dark { 0xf4f6f8 } else { 0x181c22 }).into()
}

/// Current cover-derived Oklch palette (shared by Now Playing, lyrics glow,
/// progress rings, and accent controls).
pub fn cover_palette(cx: &App) -> Option<CoverPalette> {
    let state = cx.try_global::<CanvasBackground>()?;
    resolved_track_palette(state.spec, state.cover_palette, state.track_palette)
}

/// Active base Light/Dark theme with cover or monochrome control/EQ accents
/// applied, regardless of whether the main canvas or Now Playing is active.
pub fn accent_theme(cx: &App) -> &Theme {
    cx.try_global::<CanvasBackground>()
        .and_then(|s| s.accented_base.as_ref())
        .unwrap_or_else(|| cx.global::<Theme>())
}

fn build_state(
    base: &Theme,
    spec: Spec,
    artwork_rgb: Option<u32>,
    cover_palette: Option<CoverPalette>,
    track_palette: Option<CoverPalette>,
) -> CanvasBackground {
    let canvas_palette = resolved_canvas_palette(spec, cover_palette, track_palette);
    let track_or_canvas = resolved_track_palette(spec, cover_palette, track_palette);
    let projected = projected_theme_with_palette(base, spec, artwork_rgb, canvas_palette);
    let monochrome = spec.control_accent == ControlAccentStyle::Monochrome;
    let glass = match (&projected, canvas_palette, monochrome) {
        (Some(proj), _, _) => Some(glass_projection_with_palette(
            base,
            spec,
            proj,
            canvas_palette,
        )),
        (None, _, true) => {
            let mut t = base.clone();
            apply_monochrome_accents(&mut t, spec.theme_dark);
            Some(t)
        }
        (None, Some(pal), false) => {
            let mut t = base.clone();
            apply_palette_accents(&mut t, pal, spec.theme_dark);
            Some(t)
        }
        (None, None, false) => {
            let mut t=base.clone();
            apply_monochrome_accents(&mut t,spec.theme_dark);
            Some(t)
        },
    };
    let accented_base = if monochrome {
        let mut t = base.clone();
        apply_monochrome_accents(&mut t, spec.theme_dark);
        Some(t)
    } else {
        let mut t=base.clone();
        if let Some(pal)=track_or_canvas {apply_palette_accents(&mut t,pal,spec.theme_dark);}
        else {apply_monochrome_accents(&mut t,spec.theme_dark);}
        Some(t)
    };
    CanvasBackground {
        spec,
        projected,
        glass,
        accented_base,
        artwork_rgb,
        cover_palette,
        track_palette,
    }
}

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
    let (artwork_rgb, cover_palette, track_palette) = cx
        .try_global::<CanvasBackground>()
        .map_or((None, None, None), |state| {
            (state.artwork_rgb, state.cover_palette, state.track_palette)
        });
    let next = build_state(cx.global::<Theme>(), spec, artwork_rgb, cover_palette, track_palette);
    cx.set_global(next);
    cx.refresh_windows();
}
#[cfg(test)]
fn projected_theme(base: &Theme, spec: Spec, artwork_rgb: Option<u32>) -> Option<Theme> {
    projected_theme_with_palette(base, spec, artwork_rgb, None)
}
fn projected_theme_with_palette(
    base: &Theme,
    spec: Spec,
    artwork_rgb: Option<u32>,
    palette: Option<CoverPalette>,
) -> Option<Theme> {
    let pixel = match spec.mode {
        BackgroundMode::Color => composite(spec.color, spec.mask, spec.theme_dark),
        BackgroundMode::AutoCover | BackgroundMode::Image => {
            if artwork_rgb.is_none() && spec.mask == 0 { return None; }
            let fallback = if spec.theme_dark {0x171d23} else {0xf5f6f8};
            composite_media(artwork_rgb.unwrap_or(fallback), spec.mask, spec.theme_dark)
        },
        BackgroundMode::Video|BackgroundMode::Wallpaper if cfg!(windows) => {
            if artwork_rgb.is_none()&&spec.mask==0{return None;}
            let fallback=if spec.theme_dark{0x171d23}else {0xf5f6f8};
            composite_media(artwork_rgb.unwrap_or(fallback), spec.mask, spec.theme_dark)
        },
        _ => return None,
    };
    Some(project(base, spec, pixel, palette))
}
/// Install/update only on the UI thread after the correct artwork generation
/// has completed. No cover, stopped playback or unsupported mode uses base theme.
pub fn set_artwork_rgb(cx: &mut App, artwork_rgb: Option<u32>) {
    let existing_palette = artwork_rgb.and_then(|_| {
        cx.try_global::<CanvasBackground>().and_then(|s| s.cover_palette)
    });
    set_artwork_palette(cx, artwork_rgb, existing_palette);
}

/// Update both representative artwork luminance RGB and extracted Oklch cover
/// theme palette atomically on the UI thread.
pub fn set_artwork_palette(
    cx: &mut App,
    artwork_rgb: Option<u32>,
    cover_palette: Option<CoverPalette>,
) {
    let artwork_rgb = artwork_rgb.map(|value| value & 0xffffff);
    let spec = Spec::from_app(cx);
    let existing_track = cx
        .try_global::<CanvasBackground>()
        .and_then(|state| state.track_palette);
    let next_track = if spec.mode == BackgroundMode::AutoCover {
        cover_palette
    } else {
        existing_track
    };
    if cx.try_global::<CanvasBackground>().is_some_and(|state| {
        state.artwork_rgb == artwork_rgb
            && state.cover_palette == cover_palette
            && state.track_palette == next_track
    }) {
        return;
    }
    let next = build_state(
        cx.global::<Theme>(),
        spec,
        artwork_rgb,
        cover_palette,
        next_track,
    );
    cx.set_global(next);
    cx.refresh_windows();
}

/// Update only the extracted Oklch track-cover palette (e.g. from Now Playing),
/// keeping global background `artwork_rgb` and wallpaper palette untouched.
pub fn set_cover_palette(cx: &mut App, track_palette: Option<CoverPalette>) {
    if cx
        .try_global::<CanvasBackground>()
        .is_some_and(|state| state.track_palette == track_palette)
    {
        return;
    }
    let spec = Spec::from_app(cx);
    let (artwork_rgb, cover_palette) = cx
        .try_global::<CanvasBackground>()
        .map_or((None, None), |state| (state.artwork_rgb, state.cover_palette));
    let next = build_state(
        cx.global::<Theme>(),
        spec,
        artwork_rgb,
        cover_palette,
        track_palette,
    );
    cx.set_global(next);
    cx.refresh_windows();
}
static DETAIL_MORPH_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Keeps the shell's transparent canvas palette active while the floating
/// island morphs into or out of Now Playing so the header and sidebar never
/// flash opaque white/primary background on transition frame 0.
pub fn set_detail_morph_active(active: bool) {
    DETAIL_MORPH_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn detail_morph_active() -> bool {
    DETAIL_MORPH_ACTIVE.load(Ordering::Relaxed)
}

fn regular_canvas(cx: &App) -> bool {
    let Some(models) = cx.try_global::<crate::models::Models>() else { return true; };
    if *models.immersive.read(cx) && !DETAIL_MORPH_ACTIVE.load(Ordering::Relaxed) { return false; }
    if *models.settings_open.read(cx) { return true; }
    let s = &cx.global::<SettingsGlobal>().model.read(cx).interface;
    !(s.album_layout == meliora_settings::interface::AlbumLayout::Mosaic
        && models.switcher_model.read(cx).current() == crate::navigation::ViewSwitchMessage::Albums)
}
/// Controlled page hosts subscribe to palette changes from actual artwork
/// completion (not merely Settings/Theme updates). No polling or animation.
pub fn observe_palette<T:'static>(
    cx: &mut Context<T>,
    callback: impl FnMut(&mut T,&mut Context<T>)+'static,
) -> Subscription {
    cx.observe_global::<CanvasBackground>(callback)
}
pub fn active(cx: &App) -> bool {
    regular_canvas(cx) && cx.try_global::<CanvasBackground>()
        .is_some_and(|v| v.projected.is_some())
}
pub fn theme(cx: &App) -> &Theme {
    if !regular_canvas(cx) { return cx.global::<Theme>(); }
    cx.try_global::<CanvasBackground>()
        .and_then(|v| v.projected.as_ref().or(v.accented_base.as_ref()))
        .unwrap_or_else(|| cx.global::<Theme>())
}
/// Controls and their real glass shell share an opaque color reference;
/// unlike the canvas palette, its background colors must not be transparent.
pub fn glass_theme(cx: &App) -> &Theme {
    if !regular_canvas(cx) { return cx.global::<Theme>(); }
    cx.try_global::<CanvasBackground>()
        .and_then(|v| v.glass.as_ref())
        .unwrap_or_else(|| cx.global::<Theme>())
}
#[cfg(test)]
fn glass_projection(base: &Theme, spec: Spec, projected: &Theme) -> Theme {
    glass_projection_with_palette(base, spec, projected, None)
}
fn glass_projection_with_palette(
    base: &Theme,
    spec: Spec,
    _projected: &Theme,
    palette: Option<CoverPalette>,
) -> Theme {
    let dark = spec.theme_dark;
    let accent = palette
        .map(|p| if dark { p.accent_dark } else { p.accent_light })
        .unwrap_or_else(|| rgb(if dark { 0xf4f6f8 } else { 0x181c22 }).into());
    let mut glass = base.clone();
    glass.background_primary = rgb(if dark { 0x1e242c } else { 0xf8fafc }).into();
    glass.background_secondary = rgb(if dark { 0x141921 } else { 0xffffff }).into();
    glass.text = rgb(if dark { 0xf6f9fe } else { 0x161d26 }).into();
    glass.text_secondary = rgb(if dark { 0xd6dfea } else { 0x3b4654 }).into();
    glass.text_disabled = if dark { rgba(0xd6dfeac7) } else { rgba(0x3b4654c7) };
    glass.elevated_background = rgb(if dark { 0x1e252f } else { 0xf8fafc }).into();
    glass.elevated_border_color = if dark { rgba(0xffffff38) } else { rgba(0xffffffc4) };
    glass.playback_button_hover = if dark { rgba(0xffffff22) } else { rgba(0x16222e18) };
    glass.playback_button_active = if dark { rgba(0xffffff36) } else { rgba(0x16222e2a) };
    glass.playback_button_toggled = accent;
    glass.slider_background = if dark { rgba(0xffffff45) } else { rgba(0x16222e30) };
    glass.slider_foreground = accent;
    glass.text_link = accent;
    if spec.control_accent == ControlAccentStyle::Monochrome {
        apply_monochrome_accents(&mut glass, dark);
    } else if let Some(p) = palette {
        apply_palette_accents(&mut glass, p, dark);
    } else { apply_monochrome_accents(&mut glass,dark); }
    glass.nav_button_hover = if dark { rgba(0xffffff16) } else { rgba(0x16222e12) };
    glass.nav_button_active = if dark { rgba(0xffffff2a) } else { rgba(0xffffffd8) };
    glass.nav_button_active_border = if dark { rgba(0xffffff34) } else { rgba(0x16222e1e) };
    glass.nav_button_pressed = if dark { rgba(0xffffff38) } else { rgba(0xffffffec) };
    glass.queue_item_hover = if dark { rgba(0xffffff14) } else { rgba(0x16222e10) };
    glass.queue_item_active = if dark { rgba(0xffffff28) } else { rgba(0xffffffd4) };
    glass.queue_item_selected = glass.queue_item_active;
    glass.queue_item_current = glass.queue_item_active;
    glass.border_color = if dark { rgba(0xffffff24) } else { rgba(0x1c263022) };
    glass.album_art_background = if dark { rgba(0x222a34d8) } else { rgba(0xd8dfe6d8) };
    glass
}
pub fn is_dark_canvas(cx: &App) -> bool {
    if let Some(state) = cx
        .try_global::<CanvasBackground>()
        .filter(|v| regular_canvas(cx) && v.projected.is_some())
    {
        if matches!(
            state.spec.mode,
            BackgroundMode::AutoCover
                | BackgroundMode::Image
                | BackgroundMode::Video
                | BackgroundMode::Wallpaper
        ) {
            let fallback = if state.spec.theme_dark {0x171d23} else {0xf5f6f8};
            canvas_dark(composite_media(
                state.artwork_rgb.unwrap_or(fallback),
                state.spec.mask,
                state.spec.theme_dark,
            ))
        } else {
            canvas_dark(composite(state.spec.color, state.spec.mask, state.spec.theme_dark))
        }
    } else {
        is_dark_theme(cx)
    }
}
/// Only sample the GPU backdrop when an actual non-uniform artwork layer is
/// available. Solid color / missing artwork / full black mask need no extra
/// panel capture, even if the projected palette remains enabled.
pub fn artwork_panel_glass(cx: &App) -> bool {
    regular_canvas(cx) && cx.try_global::<CanvasBackground>().is_some_and(|v| {
        matches!(
            v.spec.mode,
            BackgroundMode::AutoCover
                | BackgroundMode::Image
                | BackgroundMode::Video
                | BackgroundMode::Wallpaper
        ) && v.artwork_rgb.is_some()
            && v.spec.mask < 100
    })
}
pub fn sidebar_tint(cx: &App) -> Option<Rgba> {
    cx.try_global::<CanvasBackground>()
        .filter(|v| regular_canvas(cx) && v.projected.is_some())
        .map(|v| {
            if v.spec.theme_dark {
                rgba(0x12_18_22_44)
            } else {
                rgba(0xf8_fa_fc_4c)
            }
        })
}
fn project(base: &Theme, spec: Spec, pixel: u32, palette: Option<CoverPalette>) -> Theme {
    let mut t = base.clone();
    let dark = canvas_dark(pixel);
    let accent = palette
        .map(|p| if dark { p.accent_dark } else { p.accent_light })
        .unwrap_or_else(|| rgb(if dark { 0xf4f6f8 } else { 0x181c22 }).into());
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
    t.text = rgb(if dark { 0xf9fbff } else { 0x182028 }).into();
    t.text_secondary = rgb(if dark { 0xd4dce5 } else { 0x465260 }).into();
    t.text_link = accent;
    t.liked_song = accent;
    t.slider_foreground = accent;
    t.playback_button_toggled = accent;
    if spec.control_accent == ControlAccentStyle::Monochrome {
        apply_monochrome_accents(&mut t, dark);
    } else if let Some(p) = palette {
        apply_palette_accents(&mut t, p, dark);
    } else { apply_monochrome_accents(&mut t,dark); }
    t.text_disabled = if dark {
        rgba(0xd4dce57a)
    } else {
        rgba(0x4652607a)
    };
    t.border_color = if dark {
        rgba(0xffffff22)
    } else {
        rgba(0x28384722)
    };
    t.nav_button_hover = if dark {
        rgba(0xffffff10)
    } else {
        rgba(0xffffff52)
    };
    t.nav_button_active = if dark {
        rgba(0xffffff26)
    } else {
        rgba(0xffffff94)
    };
    t.nav_button_pressed = if dark {
        rgba(0xffffff38)
    } else {
        rgba(0xffffffb0)
    };
    t.queue_item_hover = if dark {
        rgba(0xffffff12)
    } else {
        rgba(0xffffff54)
    };
    t.queue_item_active = if dark {
        rgba(0xffffff28)
    } else {
        rgba(0xffffff98)
    };
    t.queue_item_selected = t.queue_item_active;
    t.queue_item_current = t.queue_item_active;
    t.album_art_background = if dark {
        rgba(0x222a34_cc)
    } else {
        rgba(0xd8dfe6_cc)
    };
    t
}
/// Atmospheric Day/Night tint layered over AutoCover / Image / Video media
/// backgrounds before the user's extra black mask. Night mode keeps a deep
/// slate veil for comfortable viewing; Light mode stays completely clear so
/// artwork clarity is never washed out by a milky haze.
pub fn media_theme_veil(dark_theme: bool) -> Rgba {
    if dark_theme {
        // 52% deep night slate: guarantees Night mode stays dark and easy on
        // the eyes even over pure-white album artwork.
        rgba(0x0c_11_18_85)
    } else {
        // Zero full-screen white wash: Light mode keeps the background 100%
        // crisp and relies on frosted chrome surfaces (`theme_dark`) + adaptive
        // canvas ink (`canvas_dark`) for contrast.
        rgba(0x00_00_00_00)
    }
}

/// Active radial Day/Night sweep state anchored at the clicked toggle button.
#[derive(Clone, Copy, Debug)]
struct ThemeTransitionState {
    origin: Point<Pixels>,
    started_at: Instant,
    from_dark: bool,
    to_dark: bool,
}

#[derive(Default)]
struct ThemeTransitionGlobal(Option<ThemeTransitionState>);
impl Global for ThemeTransitionGlobal {}

#[derive(Clone, Copy, Debug)]
pub struct ThemeTransitionFrame {
    pub origin: Point<Pixels>,
    pub progress: f32,
    pub raw_t: f32,
    pub from_dark: bool,
    pub to_dark: bool,
    pub running: bool,
}

const THEME_TRANSITION_BASE_MS: u64 = 420;

/// Resolve whether a stored `interface.theme` option renders as dark under `appearance`.
pub fn theme_setting_is_dark(selected: Option<&str>, appearance: gpui::WindowAppearance) -> bool {
    match selected {
        None | Some("system") => !matches!(
            appearance,
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        ),
        Some("light") => false,
        _ => true,
    }
}

/// Start a smooth radial sweep transition originating at `origin` when switching
/// between Day and Night polarities.
pub fn trigger_theme_transition(
    cx: &mut App,
    origin: Point<Pixels>,
    from_dark: bool,
    to_dark: bool,
) {
    if from_dark == to_dark || crate::util::reduced_motion_enabled(cx) {
        cx.set_global(ThemeTransitionGlobal(None));
        return;
    }
    cx.set_global(ThemeTransitionGlobal(Some(ThemeTransitionState {
        origin,
        started_at: Instant::now(),
        from_dark,
        to_dark,
    })));
    cx.refresh_windows();
}

pub fn active_theme_transition(cx: &App, now: Instant) -> Option<ThemeTransitionFrame> {
    if crate::util::reduced_motion_enabled(cx) {
        return None;
    }
    let state = cx.try_global::<ThemeTransitionGlobal>()?.0?;
    let duration_ms = crate::util::motion_duration_ms(cx, THEME_TRANSITION_BASE_MS) as f32;
    if duration_ms <= 0.0 {
        return None;
    }
    let elapsed_ms = now.saturating_duration_since(state.started_at).as_secs_f32() * 1000.0;
    let raw_t = (elapsed_ms / duration_ms).clamp(0.0, 1.0);
    if raw_t >= 1.0 {
        return None;
    }
    let progress = 1.0 - (1.0 - raw_t).powi(3);
    Some(ThemeTransitionFrame {
        origin: state.origin,
        progress,
        raw_t,
        from_dark: state.from_dark,
        to_dark: state.to_dark,
        running: true,
    })
}

/// Returns `(veil_color, animating)` so media backgrounds smoothly glide between
/// Day and Night veils during an active theme switch.
pub fn animated_media_theme_veil(cx: &App, dark_theme: bool, now: Instant) -> (Rgba, bool) {
    let target = media_theme_veil(dark_theme);
    let Some(frame) = active_theme_transition(cx, now) else {
        return (target, false);
    };
    let from = media_theme_veil(frame.from_dark);
    let to = media_theme_veil(frame.to_dark);
    let p = frame.progress;
    let lerp = |a: f32, b: f32| a + (b - a) * p;
    (
        Rgba::new(
            lerp(from.red, to.red),
            lerp(from.green, to.green),
            lerp(from.blue, to.blue),
            lerp(from.alpha, to.alpha),
        ),
        frame.running,
    )
}

fn composite_media(rgb_24: u32, mask: u8, dark_theme: bool) -> u32 {
    let [_, r, g, b] = rgb_24.to_be_bytes();
    let (veil, alpha): ([u8; 3], f64) = if dark_theme {
        ([0x0c, 0x11, 0x18], 0x85 as f64 / 255.0)
    } else {
        ([0x00, 0x00, 0x00], 0.0)
    };
    let m = 1.0 - f64::from(mask.min(100)) / 100.0;
    let src = [r, g, b];
    let ch = |i: usize| {
        (((f64::from(src[i]) * (1.0 - alpha) + f64::from(veil[i]) * alpha) * m)
            .round()
            .clamp(0.0, 255.0)) as u8
    };
    u32::from_be_bytes([0, ch(0), ch(1), ch(2)])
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
    duration_secs: f64,
    has_color: bool,
}
impl ColorTransition {
    pub fn sample(&mut self, cx: &App, now: Instant) -> (Option<Rgba>, bool) {
        let Some(s) = cx
            .try_global::<CanvasBackground>()
            .filter(|v| v.spec.mode == BackgroundMode::Color && v.projected.is_some())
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
                now.saturating_duration_since(start).as_secs_f64() / self.duration_secs.max(0.001),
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
            self.duration_secs = crate::util::motion_duration_ms(cx,150) as f64 / 1000.0;
        }
        let (color, running) = match self.started {
            Some(start) => {
                let t = now.saturating_duration_since(start).as_secs_f64() / self.duration_secs.max(0.001);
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
    fn artwork_glass_chooses_matching_contrast_without_changing_the_user_theme() {
        let base = Theme::light();
        let spec_light = Spec {mode: BackgroundMode::AutoCover, color: 0, mask: 0, theme_dark: false, reduced: false, control_accent: ControlAccentStyle::ThemeAccent};
        let spec_dark = Spec {mode: BackgroundMode::AutoCover, color: 0, mask: 0, theme_dark: true, reduced: false, control_accent: ControlAccentStyle::ThemeAccent};
        assert!(projected_theme(&base, spec_light, None).is_none());

        // Dark user theme: glass chrome stays dark + light ink even over bright artwork.
        let dark_over_dark = projected_theme(&base, spec_dark, Some(0x242d55)).unwrap();
        let dark_glass = glass_projection(&base, spec_dark, &dark_over_dark);
        assert!(dark_glass.text.red > 0.9 && dark_glass.text_secondary.red > 0.8);
        assert!(dark_glass.background_secondary.red < 0.15);
        assert_eq!(dark_glass.background_secondary.alpha, 1.0);
        let dark_over_bright = projected_theme(&base, spec_dark, Some(0xefdfcf)).unwrap();
        let dark_glass_bright = glass_projection(&base, spec_dark, &dark_over_bright);
        assert!(dark_glass_bright.text.red > 0.9 && dark_glass_bright.background_secondary.red < 0.15);

        // Light user theme over dark artwork: raw canvas text adapts to light ink,
        // while frosted glass chrome follows `theme_dark` (white surface + dark ink).
        let light_over_dark = projected_theme(&base, spec_light, Some(0x242d55)).unwrap();
        assert!(light_over_dark.text.red > 0.9);
        let light_glass = glass_projection(&base, spec_light, &light_over_dark);
        assert!(light_glass.text.red < 0.2 && light_glass.background_secondary.red > 0.9);
        assert_eq!(light_glass.button_primary, base.button_primary);
        assert!(base.text.red < 0.2);

        let masked = projected_theme(&base, Spec {mask:100,..spec_light}, None).unwrap();
        assert!(masked.text.red > 0.9);
    }
    #[test]
    fn interpolates_all_rgba_channels_exact_endpoints() {
        assert_eq!(interpolate(0, 0xffffffff, 0.), 0);
        assert_eq!(interpolate(0, 0xffffffff, 1.), 0xffffffff);
        assert_eq!(interpolate(0, 0xffffffff, 0.5), 0x80808080);
    }

    #[test]
    fn day_night_media_veil_separates_polarity_and_keeps_night_dark() {
        // Light mode has zero milky veil so artwork clarity stays untouched.
        assert_eq!(media_theme_veil(false).alpha, 0.0);
        assert!(media_theme_veil(true).alpha > 0.4);
        // Pure white artwork still yields a dark canvas in Night mode.
        assert!(canvas_dark(composite_media(0xffffff, 0, true)));
        assert!(canvas_dark(composite_media(0xefdfcf, 0, true)));
        // Light mode preserves actual artwork luminance for unboxed canvas ink.
        assert!(canvas_dark(composite_media(0x242d55, 0, false)));
        assert!(!canvas_dark(composite_media(0xefdfcf, 0, false)));
    }

    #[test]
    fn coverless_accent_is_neutral_and_real_cover_replaces_it() {
        for dark in [false,true] {
            let base=if dark {Theme::default()}else{Theme::light()};
            let spec=Spec{mode:BackgroundMode::AutoCover,color:0,mask:0,theme_dark:dark,reduced:false,control_accent:ControlAccentStyle::ThemeAccent};
            let empty=build_state(&base,spec,None,None,None);
            let neutral=empty.accented_base.unwrap();
            for color in [base.button_primary,neutral.button_primary,neutral.slider_foreground] {
                assert!((color.red-color.blue).abs()<0.07);
            }
            let orange=cover_palette_from_rgb(0xe85d26);
            let green=cover_palette_from_rgb(0x16a34a);
            let a=build_state(&base,spec,None,None,Some(orange)).accented_base.unwrap();
            let b=build_state(&base,spec,None,None,Some(green)).accented_base.unwrap();
            assert!(a.button_primary.red>a.button_primary.blue*1.25);
            assert!(b.button_primary.green>b.button_primary.red*1.15);
            assert_ne!(a.button_primary,b.button_primary);
        }
    }
    #[test]
    fn palette_replaces_fixed_purple_on_primary_buttons_and_sliders() {
        let base_dark = Theme::default();
        let warm_palette = cover_palette_from_rgb(0xe85d26); // vivid warm orange
        let spec_cover = Spec {
            mode: BackgroundMode::AutoCover,
            color: 0,
            mask: 0,
            theme_dark: true,
            reduced: false,
            control_accent: ControlAccentStyle::ThemeAccent,
        };
        let state = build_state(&base_dark, spec_cover, Some(0xe85d26), Some(warm_palette), Some(warm_palette));
        let glass = state.glass.expect("glass theme present");
        let projected = state.projected.expect("projected theme present");
        // Orange palette dominates red channel and replaces default purple.
        assert!(glass.button_primary.red > glass.button_primary.blue * 1.6);
        assert!(glass.slider_foreground.red > glass.slider_foreground.blue * 1.6);
        assert!(projected.button_primary.red > projected.button_primary.blue * 1.6);
        assert_ne!(glass.button_primary, base_dark.button_primary);

        // Monochrome control accent uses neutral white/black regardless of cover color.
        let mono_state = build_state(
            &base_dark,
            Spec {
                control_accent: ControlAccentStyle::Monochrome,
                ..spec_cover
            },
            Some(0xe85d26),
            Some(warm_palette),
            Some(warm_palette),
        );
        let mono_glass = mono_state.glass.expect("monochrome glass present");
        assert!((mono_glass.button_primary.red - mono_glass.button_primary.blue).abs() < 0.05);
        assert!(mono_glass.button_primary.red > 0.9);
        assert!(mono_glass.button_primary_text.red < 0.15);

        // Custom solid Color mode derives theme accent from the selected color.
        let spec_color = Spec {
            mode: BackgroundMode::Color,
            color: 0x16a34aff, // emerald green
            mask: 0,
            theme_dark: false,
            reduced: false,
            control_accent: ControlAccentStyle::ThemeAccent,
        };
        let color_state = build_state(&Theme::light(), spec_color, None, None, None);
        let color_glass = color_state.glass.expect("color glass theme present");
        assert!(color_glass.button_primary.green > color_glass.button_primary.red * 1.3);
        assert!(color_glass.slider_foreground.green > color_glass.slider_foreground.red * 1.3);

        // AutoCover without a background frame stays opaque (projected = None)
        // while still tinting buttons/sliders from the active track palette.
        let spec_unframed = Spec {
            mode: BackgroundMode::AutoCover,
            color: 0,
            mask: 0,
            theme_dark: true,
            reduced: false,
            control_accent: ControlAccentStyle::ThemeAccent,
        };
        let unframed_state = build_state(&base_dark, spec_unframed, None, None, Some(warm_palette));
        assert!(unframed_state.projected.is_none());
        let unframed_glass = unframed_state.glass.expect("accented glass when unframed");
        assert!(unframed_glass.button_primary.red > unframed_glass.button_primary.blue * 1.6);
    }
}
