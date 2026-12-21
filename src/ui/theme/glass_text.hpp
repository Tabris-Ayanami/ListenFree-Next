#pragma once
#include "palette.hpp"

namespace lf::ui {
// Limit the fully composed dark backdrop, not the source cover average.
// Linear sRGB slope <= 2.275; 0.005 covers half-LSB BGRA8 rounding.
inline float dark_text_background_limit(const Palette& p) noexcept {
    const auto max_bg=[](Srgb fg) {
        return (relative_luminance(fg)+0.05f)/kMinActiveTextContrast-0.05f;
    };
    return std::max(0.f,std::min(max_bg(p.primary_text),max_bg(p.secondary_text))-0.005f);
}
}
