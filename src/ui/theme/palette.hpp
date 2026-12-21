#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <string_view>

namespace lf::ui {

// Theme polarity and accessibility mode for adaptive foreground resolution.
// All values represent opaque foregrounds; text opacity is never lowered to
// mask contrast failures.
enum class ThemeMode : std::uint8_t {
    light,
    dark,
    high_contrast,
};

enum class TextRole : std::uint8_t {
    primary,
    secondary,
    selected,
    disabled,
};

enum class BackingReason : std::uint8_t {
    none,
    low_contrast_text,
    low_contrast_border,
    high_contrast_mode,
    invalid_input,
};

// 8-bit non-premultiplied sRGB color channel triple (0..255).
struct Srgb {
    std::uint8_t r{};
    std::uint8_t g{};
    std::uint8_t b{};

    constexpr bool operator==(const Srgb&) const noexcept = default;
};

// DirectWrite-compatible font role description in device-independent pixels (DIP).
// References Windows system families only; this module never ships fonts.
struct FontRole {
    float size_dip{};
    unsigned weight{};          // DirectWrite / CSS weight scale (400 regular, 600 semi-bold).
    float line_height_dip{};
    std::wstring_view family{};
    std::wstring_view fallback_family{};
    bool tabular_digits{};

    constexpr bool operator==(const FontRole&) const noexcept = default;
};

// Hierarchy aligned with existing renderer.cpp formats (heading 26/600, body 14/400,
// center/control 16/600, small 11/400) while separating island title and secondary metadata.
struct FontRoles {
    FontRole title{};
    FontRole island_title{};
    FontRole body{};
    FontRole secondary{};
    FontRole control{};
    FontRole caption{};

    constexpr bool operator==(const FontRoles&) const noexcept = default;
};

// Explicit backing scrim suggestion when the raw background luminance cannot satisfy
// active text (>= 4.5:1) or key icon/boundary (>= 3.0:1) contrast targets.
struct ScrimStyle {
    bool required{};
    Srgb color{};
    float alpha{};                          // Coverage in [0.0f, 1.0f]; 0.0f when !required.
    float effective_background_luminance{}; // Worst-case post-scrim relative luminance in [0.0f, 1.0f].
    BackingReason reason{BackingReason::none};

    constexpr bool operator==(const ScrimStyle&) const noexcept = default;
};

// Crisp edge stroke separating floating island/sidebar glass from scrolling list content.
struct StrokeStyle {
    bool required{};
    Srgb color{};
    float alpha{};     // Coverage in [0.0f, 1.0f].
    float width_dip{}; // Stroke thickness in DIP.

    constexpr bool operator==(const StrokeStyle&) const noexcept = default;
};

struct Palette {
    ThemeMode mode{ThemeMode::dark};

    // Opaque text role colors (never compensated via reduced text alpha).
    Srgb primary_text{};
    Srgb secondary_text{};
    Srgb selected_text{};
    Srgb disabled_text{};

    // Foreground control glyphs and interactive accents.
    Srgb icon_primary{};
    Srgb icon_active{};
    Srgb icon_disabled{};
    Srgb accent{};
    Srgb progress_track{};
    Srgb progress_fill{};

    // Layer hierarchy: clean list canvas -> sidebar tint -> elevated island -> popover capsule.
    Srgb list_canvas{};
    Srgb list_row_selected{};
    Srgb sidebar_tint{};
    Srgb island_tint{};
    Srgb popover_tint{};

    ScrimStyle scrim{};
    StrokeStyle stroke{};
    FontRoles fonts{};

    float input_background_luminance{};
    bool input_was_sanitized{};
    bool prefers_solid_surface{};
    bool reduce_transparency_recommended{};
    float min_active_text_contrast{};
    float min_icon_border_contrast{};

    [[nodiscard]] constexpr Srgb text(TextRole role) const noexcept {
        switch (role) {
            case TextRole::primary:
                return primary_text;
            case TextRole::secondary:
                return secondary_text;
            case TextRole::selected:
                return selected_text;
            case TextRole::disabled:
                return disabled_text;
        }
        return primary_text;
    }

    [[nodiscard]] constexpr const FontRole& font(TextRole role) const noexcept {
        switch (role) {
            case TextRole::primary:
                return fonts.body;
            case TextRole::secondary:
                return fonts.secondary;
            case TextRole::selected:
                return fonts.body;
            case TextRole::disabled:
                return fonts.body;
        }
        return fonts.body;
    }
};

inline constexpr float kMinActiveTextContrast = 4.5f;
inline constexpr float kMinIconBorderContrast = 3.0f;
inline constexpr float kReduceTransparencyScrimThreshold = 0.85f;
inline constexpr std::wstring_view kPrimarySystemFont = L"Segoe UI";
inline constexpr std::wstring_view kFallbackCjkSystemFont = L"Microsoft YaHei UI";

namespace detail {

inline constexpr float kSrgbToeLinear = 0.0031308f;
inline constexpr float kSrgbToeEncoded = 0.04045f;
// Worst-case rounding error of 8-bit UNORM sRGB compositing (+/- 0.5 LSB) plus float32 margin.
inline constexpr float kUnormQuantMargin = 0.501f / 255.0f;
inline constexpr float kNumericalSafetyMargin = 1e-5f;

[[nodiscard]] inline constexpr float luma_weight_r() noexcept { return 0.2126f; }
[[nodiscard]] inline constexpr float luma_weight_g() noexcept { return 0.7152f; }
[[nodiscard]] inline constexpr float luma_weight_b() noexcept { return 0.0722f; }

[[nodiscard]] inline constexpr FontRoles default_font_roles() noexcept {
    return FontRoles{
        .title = {26.0f, 600u, 32.0f, kPrimarySystemFont, kFallbackCjkSystemFont, false},
        .island_title = {14.0f, 600u, 18.0f, kPrimarySystemFont, kFallbackCjkSystemFont, false},
        .body = {14.0f, 400u, 20.0f, kPrimarySystemFont, kFallbackCjkSystemFont, false},
        .secondary = {12.0f, 400u, 16.0f, kPrimarySystemFont, kFallbackCjkSystemFont, false},
        .control = {16.0f, 600u, 20.0f, kPrimarySystemFont, kFallbackCjkSystemFont, false},
        .caption = {11.0f, 400u, 14.0f, kPrimarySystemFont, kFallbackCjkSystemFont, true},
    };
}

[[nodiscard]] inline Palette make_light_base() noexcept {
    Palette p{};
    p.mode = ThemeMode::light;
    p.primary_text = {0x11, 0x14, 0x1B};
    p.secondary_text = {0x3B, 0x42, 0x52};
    p.selected_text = {0xA6, 0x13, 0x38};
    p.disabled_text = {0x6C, 0x75, 0x85};
    p.icon_primary = {0x1A, 0x1F, 0x29};
    p.icon_active = {0xA6, 0x13, 0x38};
    p.icon_disabled = {0x6C, 0x75, 0x85};
    p.accent = {0xC8, 0x1D, 0x4E};
    p.progress_track = {0xCE, 0xD4, 0xE0};
    p.progress_fill = {0xC8, 0x1D, 0x4E};
    p.list_canvas = {0xF7, 0xF8, 0xFB};
    p.list_row_selected = {0xE9, 0xEC, 0xF4};
    p.sidebar_tint = {0xEC, 0xEF, 0xF6};
    p.island_tint = {0xFF, 0xFF, 0xFF};
    p.popover_tint = {0xF2, 0xF4, 0xF9};
    p.scrim.color = {0xF6, 0xF8, 0xFC};
    p.stroke = {true, {0x2D, 0x34, 0x42}, 1.0f, 1.0f};
    p.fonts = default_font_roles();
    return p;
}

[[nodiscard]] inline Palette make_dark_base() noexcept {
    Palette p{};
    p.mode = ThemeMode::dark;
    p.primary_text = {0xF5, 0xF7, 0xFC};
    p.secondary_text = {0xCB, 0xD3, 0xE3};
    p.selected_text = {0xFF, 0x9B, 0xB3};
    p.disabled_text = {0x88, 0x92, 0xA6};
    p.icon_primary = {0xEB, 0xF0, 0xFA};
    p.icon_active = {0xFF, 0x85, 0xA3};
    p.icon_disabled = {0x88, 0x92, 0xA6};
    p.accent = {0xFC, 0x80, 0x9C};
    p.progress_track = {0x3E, 0x46, 0x59};
    p.progress_fill = {0xFC, 0x80, 0x9C};
    p.list_canvas = {0x09, 0x0B, 0x10};
    p.list_row_selected = {0x1E, 0x22, 0x30};
    p.sidebar_tint = {0x14, 0x18, 0x22};
    p.island_tint = {0x1B, 0x20, 0x2E};
    p.popover_tint = {0x22, 0x28, 0x3A};
    p.scrim.color = {0x0B, 0x0E, 0x14};
    p.stroke = {true, {0xBA, 0xC6, 0xDC}, 1.0f, 1.0f};
    p.fonts = default_font_roles();
    return p;
}

[[nodiscard]] inline Palette make_high_contrast_base() noexcept {
    Palette p{};
    p.mode = ThemeMode::high_contrast;
    p.primary_text = {0xFF, 0xFF, 0xFF};
    p.secondary_text = {0xE6, 0xEC, 0xF7};
    p.selected_text = {0xFF, 0xE0, 0x66};
    p.disabled_text = {0xA7, 0xB1, 0xC2};
    p.icon_primary = {0xFF, 0xFF, 0xFF};
    p.icon_active = {0xFF, 0xE0, 0x66};
    p.icon_disabled = {0xA7, 0xB1, 0xC2};
    p.accent = {0xFF, 0xE0, 0x66};
    p.progress_track = {0x6E, 0x77, 0x8A};
    p.progress_fill = {0xFF, 0xE0, 0x66};
    p.list_canvas = {0x00, 0x00, 0x00};
    p.list_row_selected = {0x1F, 0x24, 0x33};
    p.sidebar_tint = {0x00, 0x00, 0x00};
    p.island_tint = {0x00, 0x00, 0x00};
    p.popover_tint = {0x0A, 0x0D, 0x12};
    p.scrim.color = {0x00, 0x00, 0x00};
    p.stroke = {true, {0xFF, 0xFF, 0xFF}, 1.0f, 1.5f};
    p.fonts = default_font_roles();
    p.prefers_solid_surface = true;
    p.reduce_transparency_recommended = true;
    return p;
}

} // namespace detail

// Fixed color/type roles, independent of any assumed background sample.
[[nodiscard]] inline Palette theme_tokens(ThemeMode mode) noexcept {
    switch (mode) {
        case ThemeMode::light: return detail::make_light_base();
        case ThemeMode::high_contrast: return detail::make_high_contrast_base();
        default: return detail::make_dark_base();
    }
}
 
// IEC 61966-2-1 / WCAG 2.1 sRGB transfer functions.
[[nodiscard]] inline float srgb_channel_to_linear(float channel) noexcept {
    if (!std::isfinite(channel)) return 0.0f;
    const float c = std::clamp(channel, 0.0f, 1.0f);
    if (c <= 0.04045f) return c / 12.92f;
    return std::pow((c + 0.055f) / 1.055f, 2.4f);
}

[[nodiscard]] inline float linear_channel_to_srgb(float linear) noexcept {
    if (!std::isfinite(linear)) return 0.0f;
    const float l = std::clamp(linear, 0.0f, 1.0f);
    if (l <= 0.0031308f) return 12.92f * l;
    return 1.055f * std::pow(l, 1.0f / 2.4f) - 0.055f;
}

// Normalized relative luminance in linear RGB [0.0f, 1.0f].
[[nodiscard]] inline float relative_luminance(Srgb color) noexcept {
    const float r = srgb_channel_to_linear(static_cast<float>(color.r) / 255.0f);
    const float g = srgb_channel_to_linear(static_cast<float>(color.g) / 255.0f);
    const float b = srgb_channel_to_linear(static_cast<float>(color.b) / 255.0f);
    return detail::luma_weight_r() * r + detail::luma_weight_g() * g + detail::luma_weight_b() * b;
}

// WCAG 2.1 contrast ratio in [1.0f, 21.0f]. Returns 1.0f for non-finite inputs.
[[nodiscard]] inline float contrast_ratio(float luma_a, float luma_b) noexcept {
    if (!std::isfinite(luma_a) || !std::isfinite(luma_b)) return 1.0f;
    const float a = std::clamp(luma_a, 0.0f, 1.0f);
    const float b = std::clamp(luma_b, 0.0f, 1.0f);
    const float lighter = std::max(a, b);
    const float darker = std::min(a, b);
    return (lighter + 0.05f) / (darker + 0.05f);
}

[[nodiscard]] inline float contrast_ratio(Srgb fg, Srgb bg) noexcept {
    return contrast_ratio(relative_luminance(fg), relative_luminance(bg));
}

// Composites an opaque overlay over an RGB background in gamma-encoded sRGB
// (matching Direct2D / DXGI_FORMAT_B8G8R8A8_UNORM blending in renderer.cpp).
[[nodiscard]] inline Srgb blend_srgb_unorm(Srgb bg, Srgb overlay, float alpha) noexcept {
    const float a = std::isfinite(alpha) ? std::clamp(alpha, 0.0f, 1.0f) : 1.0f;
    const float inv = 1.0f - a;
    auto mix = [&](std::uint8_t b, std::uint8_t o) noexcept -> std::uint8_t {
        const float v = std::round(inv * static_cast<float>(b) + a * static_cast<float>(o));
        return static_cast<std::uint8_t>(std::clamp(v, 0.0f, 255.0f));
    };
    return {mix(bg.r, overlay.r), mix(bg.g, overlay.g), mix(bg.b, overlay.b)};
}

[[nodiscard]] inline float blend_linear_luminance(float bg_luma, Srgb overlay, float alpha) noexcept {
    const float l = std::isfinite(bg_luma) ? std::clamp(bg_luma, 0.0f, 1.0f) : 0.0f;
    const float a = std::isfinite(alpha) ? std::clamp(alpha, 0.0f, 1.0f) : 1.0f;
    return (1.0f - a) * l + a * relative_luminance(overlay);
}

// Conservative worst-case post-scrim relative luminance for any 8-bit RGB cover color
// (including maximally saturated colors) with linear luminance `bg_luma`.
// Bounds BOTH linear-light compositing and 8-bit UNORM gamma-encoded sRGB compositing
// (including +/- 0.5 LSB integer rounding in blend_srgb_unorm):
//   - maximize == true  (dark/high-contrast): Minkowski p=2.4 analytical upper bound
//     over all linear RGB triples on dot(w, lin) == bg_luma, plus interval-bounded
//     IEC 61966-2-1 linear toe residual.
//   - maximize == false (light): exact vertex minimum of the globally concave power
//     surrogate h_i(x) = (inv * x^(1/2.4) + c_i)^2.4 on the luminance slice, minus
//     interval-bounded non-negative residual max_x max(0, h_i(x) - F_i(x)).
[[nodiscard]] inline float blend_srgb_worst_case_luminance(float bg_luma,
                                                           Srgb overlay,
                                                           float alpha,
                                                           bool maximize) noexcept {
    if (!std::isfinite(bg_luma)) return maximize ? 1.0f : 0.0f;
    const float l = std::clamp(bg_luma, 0.0f, 1.0f);
    const float a = std::isfinite(alpha) ? std::clamp(alpha, 0.0f, 1.0f) : 1.0f;
    // Exact endpoints incur zero UNORM rounding error in blend_srgb_unorm.
    if (a <= 0.0f) return l;
    const float ov_luma = relative_luminance(overlay);
    if (a >= 1.0f) return ov_luma;

    const float inv = 1.0f - a;
    constexpr float kInvGamma = 1.0f / 2.4f;
    constexpr int kToeSteps = 32;
    const std::array<float, 3> sr{
        static_cast<float>(overlay.r) / 255.0f,
        static_cast<float>(overlay.g) / 255.0f,
        static_cast<float>(overlay.b) / 255.0f,
    };
    const std::array<float, 3> w{
        detail::luma_weight_r(),
        detail::luma_weight_g(),
        detail::luma_weight_b(),
    };

    float worst = (inv * l) + (a * ov_luma);

    if (maximize) {
        // For x >= kSrgbToeLinear and y >= kSrgbToeEncoded,
        //   F_i(x) = s2l(inv * l2s(x) + u_i) <= (inv * x^(1/2.4) + c_i)^2.4,
        // where u_i = a * sr[i] + kUnormQuantMargin and c_i = (u_i + 0.055 * a) / 1.055.
        // By Minkowski's inequality (p = 2.4 >= 1):
        //   sum w_i * (inv * x_i^(1/2.4) + c_i)^2.4 <= (inv * l^(1/2.4) + ||c||_{2.4,w})^2.4.
        float c_norm_24 = 0.0f;
        float toe_residual = 0.0f;
        for (std::size_t i = 0; i < 3; ++i) {
            const float u = a * sr[i] + detail::kUnormQuantMargin;
            const float c = (u + 0.055f * a) / 1.055f;
            c_norm_24 += w[i] * std::pow(c, 2.4f);

            // Both F_i and g_i are non-decreasing; bound max(0, F_i - g_i) on each subinterval
            // over [0, kSrgbToeLinear] by F_i(x1) - g_i(x0).
            float max_eps = 0.0f;
            for (int k = 0; k < kToeSteps; ++k) {
                const float x0 = detail::kSrgbToeLinear * (static_cast<float>(k) / static_cast<float>(kToeSteps));
                const float x1 = detail::kSrgbToeLinear * (static_cast<float>(k + 1) / static_cast<float>(kToeSteps));
                const float f_hi = srgb_channel_to_linear(inv * (12.92f * x1) + u);
                const float g_lo = std::pow(inv * std::pow(x0, kInvGamma) + c, 2.4f);
                max_eps = std::max(max_eps, f_hi - g_lo);
            }
            // When y <= kSrgbToeEncoded for x >= kSrgbToeLinear, y/12.92 exceeds
            // ((y+0.055)/1.055)^2.4 by at most ~2.2e-6, bounded inside kNumericalSafetyMargin.
            toe_residual += w[i] * max_eps;
        }
        const float minkowski =
            std::pow(inv * std::pow(l, kInvGamma) + std::pow(c_norm_24, kInvGamma), 2.4f);
        worst = std::max(worst, minkowski + toe_residual + detail::kNumericalSafetyMargin);
        return std::clamp(worst, 0.0f, 1.0f);
    }

    // Light mode (minimize): h_i(x) = (inv * x^(1/2.4) + c_i)^2.4 with c_i >= 0 is
    // globally concave on [0, 1], so its minimum on the slice polytope is achieved at a vertex.
    std::array<float, 3> c_arr{};
    float neg_residual = 0.0f;
    for (std::size_t i = 0; i < 3; ++i) {
        const float u = a * sr[i] - detail::kUnormQuantMargin;
        const float c_raw = (u + 0.055f * a) / 1.055f;
        const float c = std::max(0.0f, c_raw);
        c_arr[i] = c;

        float max_diff = 0.0f;
        auto bound_interval = [&](float a_x, float b_x, int steps) noexcept {
            if (b_x <= a_x) return;
            for (int k = 0; k < steps; ++k) {
                const float t0 = static_cast<float>(k) / static_cast<float>(steps);
                const float t1 = static_cast<float>(k + 1) / static_cast<float>(steps);
                const float x0 = a_x + (b_x - a_x) * t0;
                const float x1 = a_x + (b_x - a_x) * t1;
                const float h_hi = std::pow(inv * std::pow(x1, kInvGamma) + c, 2.4f);
                const float f_lo = srgb_channel_to_linear(inv * linear_channel_to_srgb(x0) + u);
                max_diff = std::max(max_diff, h_hi - f_lo);
            }
        };

        bound_interval(0.0f, detail::kSrgbToeLinear, kToeSteps);
        if (c_raw < 0.0f) {
            bound_interval(detail::kSrgbToeLinear, 1.0f, kToeSteps);
        } else if (inv * detail::kSrgbToeEncoded + u < detail::kSrgbToeEncoded) {
            const float s_cross = std::clamp((detail::kSrgbToeEncoded - u) / inv,
                                             detail::kSrgbToeEncoded,
                                             1.0f);
            const float x_cross = srgb_channel_to_linear(s_cross);
            bound_interval(detail::kSrgbToeLinear, x_cross, kToeSteps);
        }
        neg_residual += w[i] * max_diff;
    }

    float lower_h = 2.0f;
    auto consider_vertex = [&](const std::array<float, 3>& lin) noexcept {
        float sum = 0.0f;
        for (std::size_t i = 0; i < 3; ++i) {
            sum += w[i] * std::pow(inv * std::pow(lin[i], kInvGamma) + c_arr[i], 2.4f);
        }
        lower_h = std::min(lower_h, sum);
    };

    // Enumerate vertices of [0, 1]^3 intersected with dot(w, lin) == l.
    for (std::size_t free_idx = 0; free_idx < 3; ++free_idx) {
        const std::size_t idx_a = (free_idx + 1) % 3;
        const std::size_t idx_b = (free_idx + 2) % 3;
        for (float va : {0.0f, 1.0f}) {
            for (float vb : {0.0f, 1.0f}) {
                const float rem = l - w[idx_a] * va - w[idx_b] * vb;
                const float vf = rem / w[free_idx];
                if (vf >= -1e-6f && vf <= 1.0f + 1e-6f) {
                    std::array<float, 3> lin{};
                    lin[free_idx] = std::clamp(vf, 0.0f, 1.0f);
                    lin[idx_a] = va;
                    lin[idx_b] = vb;
                    consider_vertex(lin);
                }
            }
        }
    }

    if (lower_h <= 1.0f) {
        worst = std::min(worst, std::max(0.0f, lower_h - neg_residual - detail::kNumericalSafetyMargin));
    }
    return std::clamp(worst, 0.0f, 1.0f);
}

// Resolves opaque foreground colors, system font roles, crisp border stroke, and
// explicit backing scrim recommendation for a normalized linear RGB background luminance.
// Guarantees active text >= 4.5:1 and key icons/borders >= 3.0:1 against the worst-case
// effective background luminance (both linear and 8-bit UNORM sRGB compositing).
//
// Integration contract:
// - Run ONLY when ThemeMode or the sampled background luminance statistic changes, and cache
//   the returned Palette in the adapter. Do NOT call this function per frame or per pixel.
// - `background_luminance` MUST represent the protected text/icon region directly behind
//   the foreground glyphs, NOT an arbitrary album-cover average color.
[[nodiscard]] inline Palette resolve_palette(ThemeMode mode, float background_luminance) noexcept {
    bool sanitized = false;
    bool valid_mode = true;
    Palette p{};
    switch (mode) {
        case ThemeMode::light:
            p = detail::make_light_base();
            break;
        case ThemeMode::dark:
            p = detail::make_dark_base();
            break;
        case ThemeMode::high_contrast:
            p = detail::make_high_contrast_base();
            break;
        default:
            p = detail::make_dark_base();
            valid_mode = false;
            sanitized = true;
            break;
    }

    const bool finite_input = std::isfinite(background_luminance);
    float raw_luma = 0.0f;
    if (!finite_input) {
        // Unknown background luminance: use safe polarity endpoint record and enforce opaque backing.
        raw_luma = (p.mode == ThemeMode::light) ? 1.0f : 0.0f;
        sanitized = true;
    } else {
        if (background_luminance < 0.0f || background_luminance > 1.0f) {
            sanitized = true;
        }
        raw_luma = std::clamp(background_luminance, 0.0f, 1.0f);
        if (raw_luma == 0.0f) raw_luma = 0.0f; // Normalize -0.0f.
    }

    p.input_background_luminance = raw_luma;
    p.input_was_sanitized = sanitized;

    const std::array<float, 3> active_text_lumas{
        relative_luminance(p.primary_text),
        relative_luminance(p.secondary_text),
        relative_luminance(p.selected_text),
    };
    const std::array<float, 4> icon_border_lumas{
        relative_luminance(p.icon_primary),
        relative_luminance(p.icon_active),
        relative_luminance(p.stroke.color),
        relative_luminance(p.progress_fill),
    };

    auto min_text_cr = [&](float bg_luma) noexcept {
        float best = 21.0f;
        for (float t : active_text_lumas) {
            best = std::min(best, contrast_ratio(t, bg_luma));
        }
        return best;
    };
    auto min_icon_cr = [&](float bg_luma) noexcept {
        float best = 21.0f;
        for (float i : icon_border_lumas) {
            best = std::min(best, contrast_ratio(i, bg_luma));
        }
        return best;
    };

    const bool maximize_worst_case = (p.mode != ThemeMode::light);

    if (p.mode == ThemeMode::high_contrast) {
        const float eff = relative_luminance(p.scrim.color);
        p.scrim.required = true;
        p.scrim.alpha = 1.0f;
        p.scrim.effective_background_luminance = eff;
        p.scrim.reason = BackingReason::high_contrast_mode;
        p.min_active_text_contrast = min_text_cr(eff);
        p.min_icon_border_contrast = min_icon_cr(eff);
        return p;
    }

    if (!finite_input || !valid_mode) {
        const float eff = relative_luminance(p.scrim.color);
        p.scrim.required = true;
        p.scrim.alpha = 1.0f;
        p.scrim.effective_background_luminance = eff;
        p.scrim.reason = BackingReason::invalid_input;
        p.reduce_transparency_recommended = true;
        p.min_active_text_contrast = min_text_cr(eff);
        p.min_icon_border_contrast = min_icon_cr(eff);
        return p;
    }

    const float raw_text_cr = min_text_cr(raw_luma);
    const float raw_icon_cr = min_icon_cr(raw_luma);

    if (raw_text_cr >= kMinActiveTextContrast && raw_icon_cr >= kMinIconBorderContrast) {
        p.scrim.required = false;
        p.scrim.alpha = 0.0f;
        p.scrim.effective_background_luminance = raw_luma;
        p.scrim.reason = BackingReason::none;
        p.min_active_text_contrast = raw_text_cr;
        p.min_icon_border_contrast = raw_icon_cr;
        return p;
    }

    auto meets = [&](float alpha) noexcept {
        const float eff = blend_srgb_worst_case_luminance(raw_luma, p.scrim.color, alpha, maximize_worst_case);
        return min_text_cr(eff) >= kMinActiveTextContrast && min_icon_cr(eff) >= kMinIconBorderContrast;
    };

    // Search discrete 0.01 coverage steps directly so the returned alpha matches
    // the exact value passed into blend_srgb_unorm without floating-point accumulation drift.
    int lo = 1;
    int hi = 100;
    while (lo < hi) {
        const int mid = lo + (hi - lo) / 2;
        if (meets(static_cast<float>(mid) / 100.0f)) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    int step = hi;
    while (step < 100 && !meets(static_cast<float>(step) / 100.0f)) {
        ++step;
    }

    const float alpha = static_cast<float>(step) / 100.0f;
    const float eff = blend_srgb_worst_case_luminance(raw_luma, p.scrim.color, alpha, maximize_worst_case);
    p.scrim.required = true;
    p.scrim.alpha = alpha;
    p.scrim.effective_background_luminance = eff;
    p.scrim.reason = (raw_text_cr < kMinActiveTextContrast)
                         ? BackingReason::low_contrast_text
                         : BackingReason::low_contrast_border;
    p.reduce_transparency_recommended = (alpha >= kReduceTransparencyScrimThreshold);
    p.min_active_text_contrast = min_text_cr(eff);
    p.min_icon_border_contrast = min_icon_cr(eff);
    return p;
}

} // namespace lf::ui
