//! A shared optical policy for ListenFree Liquid Glass surfaces, pills, sheets,
//! and magnifying slider/toggle thumbs.
//!
//! GPUI's GPU backdrop filter captures the scene already painted behind each
//! rounded surface, then applies rounded-SDF Snell refraction, chromatic
//! dispersion, Schlick Fresnel specular highlights, and directional reflection.
use gpui::{
    BorderStyle, Bounds, BoxShadow, Corners, Edges, Filter, Pixels, Rgba, StyleRefinement, Styled,
    Window, hsla, point, px, quad, rgb, rgba, size,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Material {
    Popover,
    Sheet,
    /// Continuous navigation/queue panels: restrained bevel, crisp optical glass.
    Panel,
    /// Floating platform switchers, search capsules, and interactive toolbars.
    Toolbar,
    /// Compact interactive pills (locate/clear, tab rails, segmented controls).
    GlassPill,
    /// Compact interactive controls inside panels/settings (dropdown triggers, action pills).
    GlassControl,
    /// Translucent Settings cards and grouped inset containers.
    GlassCard,
}

impl Material {
    pub fn filters(self) -> Vec<Filter> {
        self.filters_with_light(Filter::DEFAULT_GLASS_LIGHT_X)
    }

    pub fn filters_with_light(self, light_x: f32) -> Vec<Filter> {
        let (blur, edge, thickness, reflection) = match self {
            Self::Popover => (14., 10., 15., 0.72),
            Self::Sheet => (18., 14., 18., 0.76),
            Self::Panel => (9., 9., 13., 0.56),
            Self::Toolbar => (7., 11., 18., 0.78),
            Self::GlassPill => (6., 10., 16., 0.80),
            Self::GlassControl => (5., 8., 13., 0.76),
            Self::GlassCard => (10., 10., 14., 0.60),
        };
        vec![Filter::LiquidGlass {
            blur: px(blur),
            edge: px(edge),
            thickness: px(thickness),
            reflection,
            light_x,
        }]
    }

    /// Preserve the exact source palette RGB and cap its opacity only; no
    /// arbitrary new colors or user setting. RGB luminance selects a protective
    /// tint level for high-contrast type on light and dark materials.
    pub const fn tint_rgba(self, source: u32) -> u32 {
        let [r, g, b, a] = source.to_be_bytes();
        let dark = (r as u32 * 2126 + g as u32 * 7152 + b as u32 * 722) < 128 * 10_000;
        let cap = match (self, dark) {
            (Self::Popover, false) => 0xd8,
            (Self::Popover, true) => 0xd2,
            (Self::Sheet, false) => 0xe0,
            (Self::Sheet, true) => 0xdc,
            (Self::Panel, false) => 0xba,
            (Self::Panel, true) => 0x88,
            (Self::Toolbar, false) => 0xb8,
            (Self::Toolbar, true) => 0x38,
            (Self::GlassPill, false) => 0xb8,
            (Self::GlassPill, true) => 0x42,
            (Self::GlassControl, false) => 0xbc,
            (Self::GlassControl, true) => 0x4c,
            (Self::GlassCard, false) => 0xc8,
            (Self::GlassCard, true) => 0xa8,
        };
        (source & 0xffff_ff00) | if a < cap { a as u32 } else { cap as u32 }
    }

    pub fn tint_color(self, mut source: Rgba) -> Rgba {
        let dark = source.red * 0.2126 + source.green * 0.7152 + source.blue * 0.0722 < 0.5;
        let cap = match (self, dark) {
            (Self::Popover, false) => 0xd8,
            (Self::Popover, true) => 0xd2,
            (Self::Sheet, false) => 0xe0,
            (Self::Sheet, true) => 0xdc,
            (Self::Panel, false) => 0xba,
            (Self::Panel, true) => 0x88,
            (Self::Toolbar, false) => 0xb8,
            (Self::Toolbar, true) => 0x38,
            (Self::GlassPill, false) => 0xb8,
            (Self::GlassPill, true) => 0x42,
            (Self::GlassControl, false) => 0xbc,
            (Self::GlassControl, true) => 0x4c,
            (Self::GlassCard, false) => 0xc8,
            (Self::GlassCard, true) => 0xa8,
        };
        source.alpha = source.alpha.min(cap as f32 / 255.);
        source
    }

    pub fn tint(self, source: u32) -> Rgba {
        rgba(self.tint_rgba(source))
    }
}

/// Low-alpha optical contact shadow that lifts a Liquid Glass surface without
/// darkening the backdrop sampled behind it.
pub fn contact_shadow(dark: bool) -> BoxShadow {
    BoxShadow {
        color: hsla(0.0, 0.0, 0.0, if dark { 0.16 } else { 0.08 }),
        offset: point(px(0.0), px(4.0)),
        blur_radius: px(10.0),
        spread_radius: px(-2.0),
        inset: false,
    }
}

/// Lighter contact shadow tailored for compact Liquid Glass pills and buttons.
pub fn pill_shadow(dark: bool) -> BoxShadow {
    BoxShadow {
        color: hsla(0.0, 0.0, 0.0, if dark { 0.14 } else { 0.07 }),
        offset: point(px(0.0), px(2.0)),
        blur_radius: px(7.0),
        spread_radius: px(-1.0),
        inset: false,
    }
}

/// Crisp specular rim border for Liquid Glass capsules and sheets.
pub fn rim_border(dark: bool) -> Rgba {
    if dark {
        rgba(0xffffff_3c)
    } else {
        rgba(0xffffff_98)
    }
}

/// Subtle translucent surface tint for Liquid Glass pills (rest vs active).
pub fn pill_tint(dark: bool, active: bool) -> Rgba {
    match (dark, active) {
        (true, true) => rgba(0x26_30_40_c4),
        (true, false) => rgba(0x14_1a_24_8c),
        (false, true) => rgba(0xff_ff_ff_ec),
        (false, false) => rgba(0xff_ff_ff_c4),
    }
}

/// Hover tint for Liquid Glass pills.
pub fn pill_hover_tint(dark: bool, active: bool) -> Rgba {
    match (dark, active) {
        (true, true) => rgba(0x32_3e_50_d8),
        (true, false) => rgba(0x1e_26_34_a6),
        (false, true) => rgba(0xff_ff_ff_f6),
        (false, false) => rgba(0xff_ff_ff_dc),
    }
}

/// Tactile raised Liquid Glass droplet hover style for circular/compact icon
/// controls. Pair with `.border_1().border_color(rgba(0x00_00_00_00))` at rest
/// so hovering lifts a crisp refractive dome off the surface without shifting
/// inner glyph geometry by 1px.
pub fn droplet_hover(style: StyleRefinement, dark: bool) -> StyleRefinement {
    let tint = if dark {
        rgba(0xffffff_22)
    } else {
        rgba(0xffffff_78)
    };
    let rim = if dark {
        rgba(0xffffff_5c)
    } else {
        rgba(0xffffff_cc)
    };
    let shadow = BoxShadow {
        color: hsla(0.0, 0.0, 0.0, if dark { 0.28 } else { 0.14 }),
        offset: point(px(0.0), px(3.0)),
        blur_radius: px(8.5),
        spread_radius: px(-1.0),
        inset: false,
    };
    style
        .backdrop_filter(vec![Filter::LiquidGlass {
            blur: px(2.4),
            edge: px(8.0),
            thickness: px(15.0),
            reflection: 0.92,
            light_x: Filter::DEFAULT_GLASS_LIGHT_X,
        }])
        .bg(tint)
        .border_color(rim)
        .shadow(vec![shadow])
}

/// Pressed Liquid Glass droplet settle for circular/compact icon controls.
pub fn droplet_active(style: StyleRefinement, dark: bool) -> StyleRefinement {
    let tint = if dark {
        rgba(0xffffff_32)
    } else {
        rgba(0xffffff_96)
    };
    let rim = if dark {
        rgba(0xffffff_6e)
    } else {
        rgba(0xffffff_dc)
    };
    let shadow = BoxShadow {
        color: hsla(0.0, 0.0, 0.0, if dark { 0.20 } else { 0.10 }),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(4.0),
        spread_radius: px(-1.0),
        inset: false,
    };
    style
        .backdrop_filter(vec![Filter::LiquidGlass {
            blur: px(1.8),
            edge: px(7.0),
            thickness: px(12.0),
            reflection: 0.88,
            light_x: Filter::DEFAULT_GLASS_LIGHT_X,
        }])
        .bg(tint)
        .border_color(rim)
        .shadow(vec![shadow])
}

/// Optical Liquid Glass filter parameters for magnifying slider/toggle thumbs.
/// At rest the thumb is a frosted-clear glass lens; as `press_t` approaches 1.0
/// blur tightens and refraction/reflection surge so the underlying track bends
/// visibly right through the enlarged droplet.
pub fn thumb_filters(press_t: f32, hover_t: f32) -> [Filter; 1] {
    let p = press_t.clamp(0.0, 1.0);
    let h = hover_t.clamp(0.0, 1.0).max(p);
    let blur = 2.0 - 0.65 * p - 0.15 * (h - p).max(0.0);
    let edge = 5.5 + 1.0 * h + 2.0 * p;
    let thickness = 9.5 + 2.5 * h + 6.5 * p;
    let reflection = 0.84 + 0.04 * h + 0.08 * p;
    [Filter::LiquidGlass {
        blur: px(blur.max(1.0)),
        edge: px(edge),
        thickness: px(thickness),
        reflection: reflection.min(0.98),
        light_x: Filter::DEFAULT_GLASS_LIGHT_X,
    }]
}

/// Paints an Apple Liquid Glass droplet thumb (used by progress sliders,
/// volume sliders, settings sliders, and toggle switches).
///
/// Combines:
/// 1. Subtle lifted contact drop shadow (scales smoothly with `press_t`),
/// 2. Tight-scissor GPU `Filter::LiquidGlass` refraction over the live track,
/// 3. Translucent glass body fill that clears out on press into a magnifying lens,
/// 4. Bright specular rim border + upper meniscus sheen.
pub fn paint_liquid_glass_thumb(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    dark: bool,
    press_t: f32,
    hover_t: f32,
) {
    let p = press_t.clamp(0.0, 1.0);
    let h = hover_t.clamp(0.0, 1.0).max(p);
    let radii = Corners::all(radius).clamp_radii_for_quad_size(bounds.size);

    let shadow = BoxShadow {
        color: hsla(0.0, 0.0, 0.0, (if dark { 0.22 } else { 0.14 }) + 0.06 * p),
        offset: point(px(0.0), px(1.5 + 1.5 * p)),
        blur_radius: px(4.5 + 3.5 * p + 1.0 * h),
        spread_radius: px(-0.5),
        inset: false,
    };
    window.paint_drop_shadows(bounds, radii, &[shadow]);

    let filters = thumb_filters(p, h);
    window.paint_backdrop_filter(bounds, radii, &filters);

    // At rest: frosted luminous glass capsule clearly legible on any track.
    // On press: turns crystal-clear (alpha ~0.18) so the refracted track shines through!
    let fill_alpha = if dark {
        0.54 - 0.36 * p + 0.06 * (h - p).max(0.0)
    } else {
        0.64 - 0.44 * p + 0.06 * (h - p).max(0.0)
    };
    let fill = Rgba::new(0.97, 0.985, 1.0, fill_alpha.clamp(0.14, 0.78));
    let border_alpha = if dark {
        0.56 + 0.28 * p + 0.08 * h
    } else {
        0.72 + 0.20 * p + 0.06 * h
    };
    let border = Rgba::new(1.0, 1.0, 1.0, border_alpha.clamp(0.0, 0.96));
    window.paint_quad(quad(
        bounds,
        radii,
        fill,
        Edges::all(px(1.0)),
        border,
        BorderStyle::Solid,
    ));

    // Upper-edge specular meniscus glint for authentic tactile lens depth.
    let w: f32 = bounds.size.width.into();
    let ht: f32 = bounds.size.height.into();
    if w >= 8.0 && ht >= 5.0 {
        let inset_x = (w * 0.20).clamp(1.6, 5.0);
        let glint_w = (w - inset_x * 2.0).max(3.5);
        let glint_h = (1.1 + 0.4 * p).min(ht * 0.24);
        let glint_bounds = Bounds {
            origin: point(bounds.origin.x + px(inset_x), bounds.origin.y + px(1.2)),
            size: size(px(glint_w), px(glint_h)),
        };
        let glint = Rgba::new(1.0, 1.0, 1.0, (0.48 + 0.26 * p).min(0.82));
        window.paint_quad(quad(
            glint_bounds,
            Corners::all(px(glint_h * 0.5)),
            glint,
            Edges::all(px(0.0)),
            rgb(0x000000),
            BorderStyle::Solid,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_rgb_and_existing_alpha_are_preserved() {
        assert_eq!(Material::Sheet.tint_rgba(0x252d36ff), 0x252d36dc);
        assert_eq!(Material::Sheet.tint_rgba(0xf7f8fbff), 0xf7f8fbe0);
        assert_eq!(Material::Popover.tint_rgba(0x11223344), 0x11223344);
        assert_eq!(Material::Popover.tint_rgba(0xffffffff), 0xffffffd8);
        assert_eq!(Material::Panel.tint_rgba(0x20242aff), 0x20242a88);
        assert_eq!(Material::Panel.tint_rgba(0xf6f7faff), 0xf6f7faba);
        assert_eq!(Material::GlassPill.tint_rgba(0x20242aff), 0x20242a42);
        assert_eq!(Material::GlassCard.tint_rgba(0xf6f7faff), 0xf6f7fac8);
        assert_eq!(Material::GlassCard.tint_rgba(0x1e252fcc), 0x1e252fa8);
    }

    #[test]
    fn thumb_filters_stay_positive_and_increase_refraction_on_press() {
        let [Filter::LiquidGlass {
            blur: rest_blur,
            thickness: rest_thick,
            reflection: rest_refl,
            ..
        }] = thumb_filters(0.0, 0.0)
        else {
            panic!("expected LiquidGlass");
        };
        let [Filter::LiquidGlass {
            blur: press_blur,
            thickness: press_thick,
            reflection: press_refl,
            ..
        }] = thumb_filters(1.0, 1.0)
        else {
            panic!("expected LiquidGlass");
        };
        assert!(f32::from(rest_blur) > 0.0 && f32::from(press_blur) > 0.0);
        assert!(f32::from(press_thick) > f32::from(rest_thick));
        assert!(press_refl > rest_refl);
    }

    #[test]
    fn droplet_hover_and_active_apply_liquid_glass_and_shadow() {
        let hover = droplet_hover(StyleRefinement::default(), true);
        assert!(hover.backdrop_filter.is_some());
        assert!(hover.box_shadow.is_some());
        let active = droplet_active(StyleRefinement::default(), false);
        assert!(active.backdrop_filter.is_some());
        assert!(active.box_shadow.is_some());
    }
}
