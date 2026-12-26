//! A shared optical policy for ListenFree menus and dense modal sheets.
//!
//! GPUI's GPU backdrop filter captures the scene already painted behind each
//! rounded surface, then paints tint and crisp controls. Sheets use a stronger
//! Gaussian body and gentler optical bevel than the island to protect dense text.
use gpui::{Filter, Rgba, px, rgba};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Material {
    Popover,
    Sheet,
    /// Continuous navigation/queue panels: restrained bevel, no heavy sheet blur.
    Panel,
    /// Original Playlist/Search/Radio 20px frosted toolbar, optical edges.
    Toolbar,
}
impl Material {
    pub fn filters(self) -> Vec<Filter> {
        let (blur, edge, thickness, reflection) = match self {
            Self::Popover => (12., 9., 11., 0.60),
            Self::Sheet => (16., 12., 14., 0.64),
            Self::Panel => (10., 7., 8., 0.38),
            Self::Toolbar => (20., 7., 8., 0.38),
        };
        vec![Filter::LiquidGlass {
            blur: px(blur),
            edge: px(edge),
            thickness: px(thickness),
            reflection,
            light_x: Filter::DEFAULT_GLASS_LIGHT_X,
        }]
    }

    /// Preserve the exact source palette RGB and cap its opacity only; no
    /// arbitrary new colors or user setting. RGB luminance selects a protective
    /// tint level for high-contrast type on light and dark materials.
    pub const fn tint_rgba(self, source: u32) -> u32 {
        let [r, g, b, a] = source.to_be_bytes();
        let dark = (r as u32 * 2126 + g as u32 * 7152 + b as u32 * 722) < 128 * 10_000;
        let cap = match (self, dark) {
            (Self::Popover, false) => 0xcc,
            (Self::Popover, true) => 0xb8,
            (Self::Sheet, false) => 0xd4,
            (Self::Sheet, true) => 0xd6,
            (Self::Panel, false) => 0x50,
            (Self::Panel, true) => 0x66,
            (Self::Toolbar, false) => 0x29,
            (Self::Toolbar, true) => 0x1f,
        };
        (source & 0xffff_ff00) | if a < cap { a as u32 } else { cap as u32 }
    }

    pub fn tint_color(self, mut source: Rgba) -> Rgba {
        let dark = source.red * 0.2126 + source.green * 0.7152 + source.blue * 0.0722 < 0.5;
        let cap = match (self, dark) {
            (Self::Popover, false) => 0xcc,
            (Self::Popover, true) => 0xb8,
            (Self::Sheet, false) => 0xd4,
            (Self::Sheet, true) => 0xd6,
            (Self::Panel, false) => 0x50,
            (Self::Panel, true) => 0x66,
            (Self::Toolbar, false) => 0x29,
            (Self::Toolbar, true) => 0x1f,
        };
        source.alpha = source.alpha.min(cap as f32 / 255.);
        source
    }

    pub fn tint(self, source: u32) -> Rgba {
        rgba(self.tint_rgba(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_rgb_and_existing_alpha_are_preserved() {
        assert_eq!(Material::Sheet.tint_rgba(0x252d36ff), 0x252d36d6);
        assert_eq!(Material::Sheet.tint_rgba(0xf7f8fbff), 0xf7f8fbd4);
        assert_eq!(Material::Popover.tint_rgba(0x11223344), 0x11223344);
        assert_eq!(Material::Popover.tint_rgba(0xffffffff), 0xffffffcc);
        assert_eq!(Material::Panel.tint_rgba(0x20242aff), 0x20242a66);
        assert_eq!(Material::Panel.tint_rgba(0xf6f7faff), 0xf6f7fa50);
    }
}
