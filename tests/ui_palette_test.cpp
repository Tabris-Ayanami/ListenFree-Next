#include "ui/theme/palette.hpp"

#include <array>
#include <cmath>
#include <cstdio>
#include <limits>

namespace {

int fail(int code, const char* msg) {
    std::fprintf(stderr, "FAIL (%d): %s\n", code, msg);
    return code;
}

bool verify_palette_invariants(const lf::ui::Palette& p,
                               lf::ui::ThemeMode expected_mode,
                               int base_code) {
    using namespace lf::ui;
    if (p.mode != expected_mode) return fail(base_code + 1, "unexpected mode"), false;
    if (!std::isfinite(p.input_background_luminance) ||
        p.input_background_luminance < 0.0f || p.input_background_luminance > 1.0f) {
        return fail(base_code + 2, "input_background_luminance out of range"), false;
    }
    if (!std::isfinite(p.scrim.alpha) || p.scrim.alpha < 0.0f || p.scrim.alpha > 1.0f) {
        return fail(base_code + 3, "scrim alpha out of range"), false;
    }
    if (!p.scrim.required && p.scrim.alpha != 0.0f) {
        return fail(base_code + 4, "non-required scrim must have zero alpha"), false;
    }
    if (p.scrim.required && p.scrim.alpha <= 0.0f) {
        return fail(base_code + 5, "required scrim must have positive alpha"), false;
    }
    if (!std::isfinite(p.scrim.effective_background_luminance) ||
        p.scrim.effective_background_luminance < 0.0f ||
        p.scrim.effective_background_luminance > 1.0f) {
        return fail(base_code + 6, "effective_background_luminance out of range"), false;
    }

    const float eff = p.scrim.effective_background_luminance;
    for (TextRole role : {TextRole::primary, TextRole::secondary, TextRole::selected}) {
        const float cr = contrast_ratio(relative_luminance(p.text(role)), eff);
        if (cr + 1e-4f < kMinActiveTextContrast) {
            return fail(base_code + 7, "active text contrast below 4.5:1"), false;
        }
    }
    for (Srgb icon : {p.icon_primary, p.icon_active, p.stroke.color, p.progress_fill}) {
        const float cr = contrast_ratio(relative_luminance(icon), eff);
        if (cr + 1e-4f < kMinIconBorderContrast) {
            return fail(base_code + 8, "icon/border/progress contrast below 3.0:1"), false;
        }
    }
    if (p.min_active_text_contrast + 1e-4f < kMinActiveTextContrast) {
        return fail(base_code + 9, "reported min_active_text_contrast below 4.5:1"), false;
    }
    if (p.min_icon_border_contrast + 1e-4f < kMinIconBorderContrast) {
        return fail(base_code + 10, "reported min_icon_border_contrast below 3.0:1"), false;
    }
    if (!p.stroke.required || p.stroke.width_dip < 1.0f || p.stroke.alpha != 1.0f) {
        return fail(base_code + 11, "invalid crisp boundary stroke"), false;
    }

    // System fonts only, sensible DIP sizes and weights matching DirectWrite scale.
    for (const FontRole* fr : {&p.fonts.title, &p.fonts.island_title, &p.fonts.body,
                               &p.fonts.secondary, &p.fonts.control, &p.fonts.caption}) {
        if (fr->family.empty() || fr->fallback_family.empty()) {
            return fail(base_code + 12, "empty system font family"), false;
        }
        if (fr->size_dip < 10.0f || fr->line_height_dip <= fr->size_dip) {
            return fail(base_code + 13, "invalid font DIP metrics"), false;
        }
        if (fr->weight < 400u || fr->weight > 700u) {
            return fail(base_code + 14, "invalid font weight"), false;
        }
    }
    if (!p.fonts.caption.tabular_digits) {
        return fail(base_code + 15, "caption/clock font role must enable tabular digits"), false;
    }

    // Hierarchy separation: list canvas, sidebar tint, island tint, popover tint must be distinct
    // in standard light/dark modes.
    if (expected_mode != ThemeMode::high_contrast) {
        if (p.list_canvas == p.sidebar_tint || p.sidebar_tint == p.island_tint ||
            p.island_tint == p.popover_tint || p.list_canvas == p.list_row_selected) {
            return fail(base_code + 16, "surface hierarchy layers must be distinct"), false;
        }
    }
    return true;
}

bool verify_concrete_cover(lf::ui::ThemeMode mode,
                           lf::ui::Srgb cover,
                           const char* label,
                           int base_code) {
    using namespace lf::ui;
    const float bg_luma = relative_luminance(cover);
    const Palette p = resolve_palette(mode, bg_luma);
    if (!verify_palette_invariants(p, mode, base_code)) {
        std::fprintf(stderr, "  cover=%s luma=%.4f\n", label, bg_luma);
        return false;
    }

    // Real gamma-encoded sRGB-UNORM composite check (Direct2D / BGRA8_UNORM path).
    const Srgb composited_unorm = blend_srgb_unorm(cover, p.scrim.color, p.scrim.alpha);
    const float unorm_luma = relative_luminance(composited_unorm);
    // Real linear-light composite check.
    const float linear_luma = blend_linear_luminance(bg_luma, p.scrim.color, p.scrim.alpha);

    for (TextRole role : {TextRole::primary, TextRole::secondary, TextRole::selected}) {
        const float text_l = relative_luminance(p.text(role));
        // Allow tiny rounding slack from 8-bit integer rounding in blend_srgb_unorm (<= 0.05).
        if (contrast_ratio(text_l, unorm_luma) < kMinActiveTextContrast - 0.05f) {
            std::fprintf(stderr, "  unorm cover=%s alpha=%.2f text_cr=%.3f\n",
                         label, p.scrim.alpha, contrast_ratio(text_l, unorm_luma));
            return fail(base_code + 20, "sRGB-UNORM composited active text below 4.5:1"), false;
        }
        if (contrast_ratio(text_l, linear_luma) + 1e-3f < kMinActiveTextContrast) {
            std::fprintf(stderr, "  linear cover=%s alpha=%.2f text_cr=%.3f\n",
                         label, p.scrim.alpha, contrast_ratio(text_l, linear_luma));
            return fail(base_code + 21, "linear composited active text below 4.5:1"), false;
        }
    }
    for (Srgb icon : {p.icon_primary, p.icon_active, p.stroke.color, p.progress_fill}) {
        const float icon_l = relative_luminance(icon);
        if (contrast_ratio(icon_l, unorm_luma) < kMinIconBorderContrast - 0.05f) {
            return fail(base_code + 22, "sRGB-UNORM composited icon/border below 3.0:1"), false;
        }
        if (contrast_ratio(icon_l, linear_luma) + 1e-3f < kMinIconBorderContrast) {
            return fail(base_code + 23, "linear composited icon/border below 3.0:1"), false;
        }
    }
    return true;
}

} // namespace

int main() {
    using namespace lf::ui;

    // 1. Contrast math sanity checks.
    if (std::fabs(relative_luminance({0, 0, 0}) - 0.0f) > 1e-6f) {
        return fail(1, "black luminance must be 0");
    }
    if (std::fabs(relative_luminance({255, 255, 255}) - 1.0f) > 1e-5f) {
        return fail(2, "white luminance must be 1");
    }
    if (std::fabs(contrast_ratio({0, 0, 0}, {255, 255, 255}) - 21.0f) > 1e-3f) {
        return fail(3, "black/white contrast must be 21:1");
    }
    if (std::fabs(contrast_ratio(0.5f, 0.5f) - 1.0f) > 1e-6f) {
        return fail(4, "identical luminance contrast must be 1:1");
    }

    // 2. Endpoint tests (0.0 and 1.0) across all modes.
    {
        const auto light_black = resolve_palette(ThemeMode::light, 0.0f);
        if (!verify_palette_invariants(light_black, ThemeMode::light, 100)) return 100;
        if (!light_black.scrim.required || light_black.scrim.reason != BackingReason::low_contrast_text) {
            return fail(120, "light mode on black cover must request backing scrim");
        }
        if (light_black.input_was_sanitized) return fail(121, "0.0 should not be sanitized");

        const auto light_white = resolve_palette(ThemeMode::light, 1.0f);
        if (!verify_palette_invariants(light_white, ThemeMode::light, 130)) return 130;
        if (light_white.scrim.required || light_white.scrim.reason != BackingReason::none) {
            return fail(150, "light mode on white cover should not require scrim");
        }

        const auto dark_black = resolve_palette(ThemeMode::dark, 0.0f);
        if (!verify_palette_invariants(dark_black, ThemeMode::dark, 160)) return 160;
        if (dark_black.scrim.required || dark_black.scrim.reason != BackingReason::none) {
            return fail(180, "dark mode on black cover should not require scrim");
        }

        const auto dark_white = resolve_palette(ThemeMode::dark, 1.0f);
        if (!verify_palette_invariants(dark_white, ThemeMode::dark, 190)) return 190;
        if (!dark_white.scrim.required || dark_white.scrim.reason != BackingReason::low_contrast_text) {
            return fail(210, "dark mode on white cover must request backing scrim");
        }
        if (!dark_white.reduce_transparency_recommended) {
            return fail(211, "dark mode on white cover requires heavy scrim -> reduce transparency hint");
        }

        const auto neg_zero = resolve_palette(ThemeMode::dark, -0.0f);
        if (std::signbit(neg_zero.input_background_luminance)) {
            return fail(212, "-0.0 should be normalized to +0.0");
        }
    }

    // 3. Synthetic covers: black, white, mid-gray, and maximally saturated primaries/secondaries.
    struct NamedCover {
        const char* name;
        Srgb color;
    };
    constexpr std::array<NamedCover, 11> kCovers{{
        {"black", {0, 0, 0}},
        {"white", {255, 255, 255}},
        {"mid_gray", {128, 128, 128}},
        {"sat_red", {255, 0, 0}},
        {"sat_green", {0, 255, 0}},
        {"sat_blue", {0, 0, 255}},
        {"sat_yellow", {255, 255, 0}},
        {"sat_cyan", {0, 255, 255}},
        {"sat_magenta", {255, 0, 255}},
        {"neon_orange", {255, 112, 0}},
        {"deep_indigo", {28, 0, 140}},
    }};

    for (ThemeMode mode : {ThemeMode::light, ThemeMode::dark, ThemeMode::high_contrast}) {
        int code = 300 + static_cast<int>(mode) * 100;
        for (const auto& c : kCovers) {
            if (!verify_concrete_cover(mode, c.color, c.name, code)) return code;
            code += 3;
        }
    }

    // 4. Dense luminance sweep [0, 1] at 0.005 step (201 samples per mode).
    for (ThemeMode mode : {ThemeMode::light, ThemeMode::dark, ThemeMode::high_contrast}) {
        for (int i = 0; i <= 200; ++i) {
            const float luma = static_cast<float>(i) / 200.0f;
            const auto p = resolve_palette(mode, luma);
            if (!verify_palette_invariants(p, mode, 600)) return 600;
        }
    }

    // 5. Monotonicity check: light mode scrim decreases as background gets brighter;
    //    dark mode scrim increases as background gets brighter.
    {
        const float l_dark = resolve_palette(ThemeMode::light, 0.0f).scrim.alpha;
        const float l_mid = resolve_palette(ThemeMode::light, 0.5f).scrim.alpha;
        const float l_bright = resolve_palette(ThemeMode::light, 1.0f).scrim.alpha;
        if (!(l_dark >= l_mid && l_mid >= l_bright)) {
            return fail(700, "light mode scrim alpha must be non-increasing with luminance");
        }
        const float d_dark = resolve_palette(ThemeMode::dark, 0.0f).scrim.alpha;
        const float d_mid = resolve_palette(ThemeMode::dark, 0.5f).scrim.alpha;
        const float d_bright = resolve_palette(ThemeMode::dark, 1.0f).scrim.alpha;
        if (!(d_dark <= d_mid && d_mid <= d_bright)) {
            return fail(701, "dark mode scrim alpha must be non-decreasing with luminance");
        }
    }

    // 6. Invalid, out-of-range, NaN, Inf, and unknown enum inputs.
    {
        const float nan = std::numeric_limits<float>::quiet_NaN();
        const float pos_inf = std::numeric_limits<float>::infinity();
        const float neg_inf = -std::numeric_limits<float>::infinity();

        for (float bad : {nan, pos_inf, neg_inf}) {
            for (ThemeMode mode : {ThemeMode::light, ThemeMode::dark}) {
                const auto p = resolve_palette(mode, bad);
                if (!verify_palette_invariants(p, mode, 710)) return 710;
                if (!p.input_was_sanitized || !p.scrim.required || p.scrim.alpha != 1.0f ||
                    p.scrim.reason != BackingReason::invalid_input ||
                    !p.reduce_transparency_recommended) {
                    return fail(730, "non-finite input must fail safe with opaque scrim");
                }
            }
            const auto hc_bad = resolve_palette(ThemeMode::high_contrast, bad);
            if (!verify_palette_invariants(hc_bad, ThemeMode::high_contrast, 740)) return 740;
            if (!hc_bad.input_was_sanitized || !hc_bad.scrim.required || hc_bad.scrim.alpha != 1.0f) {
                return fail(760, "high contrast must keep opaque scrim on non-finite input");
            }
        }

        const auto under = resolve_palette(ThemeMode::dark, -0.5f);
        if (!verify_palette_invariants(under, ThemeMode::dark, 770)) return 770;
        if (!under.input_was_sanitized || under.input_background_luminance != 0.0f) {
            return fail(785, "negative finite luminance must clamp to 0.0 and set sanitized");
        }

        const auto over = resolve_palette(ThemeMode::light, 2.5f);
        if (!verify_palette_invariants(over, ThemeMode::light, 790)) return 790;
        if (!over.input_was_sanitized || over.input_background_luminance != 1.0f) {
            return fail(805, "luminance > 1 must clamp to 1.0 and set sanitized");
        }

        const auto unknown_mode = resolve_palette(static_cast<ThemeMode>(99), 0.5f);
        if (!verify_palette_invariants(unknown_mode, ThemeMode::dark, 810)) return 810;
        if (!unknown_mode.input_was_sanitized || !unknown_mode.scrim.required ||
            unknown_mode.scrim.alpha != 1.0f ||
            unknown_mode.scrim.reason != BackingReason::invalid_input) {
            return fail(830, "unknown ThemeMode enum must fail safe to dark with opaque scrim");
        }

        // Unknown TextRole fallback.
        if (unknown_mode.text(static_cast<TextRole>(99)) != unknown_mode.primary_text) {
            return fail(831, "unknown TextRole must fall back to primary_text");
        }
    }

    // 7. High-contrast invariants: always solid opaque surface, AAA text (>= 7:1), thick rim.
    {
        for (float luma : {0.0f, 0.2f, 0.5f, 0.8f, 1.0f}) {
            const auto hc = resolve_palette(ThemeMode::high_contrast, luma);
            if (!verify_palette_invariants(hc, ThemeMode::high_contrast, 840)) return 840;
            if (!hc.prefers_solid_surface || !hc.reduce_transparency_recommended ||
                !hc.scrim.required || hc.scrim.alpha != 1.0f ||
                hc.scrim.reason != BackingReason::high_contrast_mode ||
                hc.stroke.width_dip < 1.5f) {
                return fail(860, "high contrast mode flags/stroke mismatch");
            }
            if (hc.min_active_text_contrast < 7.0f) {
                return fail(861, "high contrast active text must achieve WCAG AAA >= 7:1");
            }
        }
    }

    // 8. Verify light/dark polarity keeps disabled text visually distinct and opaque.
    {
        const auto light = resolve_palette(ThemeMode::light, 1.0f);
        const auto dark = resolve_palette(ThemeMode::dark, 0.0f);
        if (light.disabled_text == light.primary_text ||
            light.disabled_text == light.secondary_text ||
            dark.disabled_text == dark.primary_text ||
            dark.disabled_text == dark.secondary_text) {
            return fail(900, "disabled text must remain distinct from active text roles");
        }
        // In light mode, luminance rises primary < secondary < disabled.
        if (!(relative_luminance(light.primary_text) < relative_luminance(light.secondary_text) &&
              relative_luminance(light.secondary_text) < relative_luminance(light.disabled_text))) {
            return fail(901, "light mode text luminance ordering mismatch");
        }
        // In dark mode, luminance falls primary > secondary > disabled.
        if (!(relative_luminance(dark.primary_text) > relative_luminance(dark.secondary_text) &&
              relative_luminance(dark.secondary_text) > relative_luminance(dark.disabled_text))) {
            return fail(902, "dark mode text luminance ordering mismatch");
        }
    }

    std::puts("OK: ui_palette_test passed (all endpoints, 11 synthetic covers x 3 modes, "
              "201-step sweep x 3 modes, monotonicity, NaN/Inf/clamp/enum safety, high contrast)");
    return 0;
}
