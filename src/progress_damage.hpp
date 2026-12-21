#pragma once
#include <algorithm>
#include <cmath>

namespace lf {
struct ProgressDamage {
    unsigned top{}, bottom{};
    explicit operator bool() const noexcept { return top<bottom; }
};
// Full-width strip, clipped in physical pixels with room for antialiasing.
inline ProgressDamage progress_damage(unsigned height,float dpi,float top,float bottom) noexcept {
    if (!height||!std::isfinite(dpi)||dpi<=0||!std::isfinite(top)||!std::isfinite(bottom)||top>=bottom)
        return {};
    const auto px=[&](double y){ return static_cast<unsigned>(std::clamp(y,0.0,double(height))); };
    return {px(std::floor(double(top)*dpi)-2.0),px(std::ceil(double(bottom)*dpi)+2.0)};
}
}
