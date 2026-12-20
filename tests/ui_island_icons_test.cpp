#include "ui/icons/island_icons.hpp"

#include <cmath>
#include <cstdlib>
#include <iostream>
#include <span>
#include <string_view>

namespace {

int failures = 0;

void expect(bool condition, std::string_view message) {
    if (!condition) {
        std::cerr << "FAIL: " << message << '\n';
        ++failures;
    }
}

bool in_safe_bounds(lf::ui::Point2f p) {
    return std::isfinite(p.x) && std::isfinite(p.y) &&
           p.x >= lf::ui::kIconSafeMargin &&
           p.x <= lf::ui::kIconGridSize - lf::ui::kIconSafeMargin &&
           p.y >= lf::ui::kIconSafeMargin &&
           p.y <= lf::ui::kIconGridSize - lf::ui::kIconSafeMargin;
}

bool is_zero(lf::ui::Point2f p) {
    return p.x == 0.0f && p.y == 0.0f;
}

bool paths_equal(std::span<const lf::ui::PathCommand> a,
                 std::span<const lf::ui::PathCommand> b) {
    if (a.size() != b.size()) {
        return false;
    }
    for (std::size_t i = 0; i < a.size(); ++i) {
        if (!(a[i] == b[i])) {
            return false;
        }
    }
    return true;
}

void validate_path(lf::ui::IconId id, lf::ui::IconVariant variant) {
    const auto path = lf::ui::icon_path(id, variant);
    const auto meta = lf::ui::icon_meta(id, variant);

    expect(!path.empty(), "icon path must be non-empty");
    expect(path.front().verb == lf::ui::PathVerb::move, "path must begin with move");

    bool in_subpath = false;
    bool has_segment = false;
    std::size_t closed_count = 0;
    std::size_t open_count = 0;

    for (const auto& cmd : path) {
        switch (cmd.verb) {
            case lf::ui::PathVerb::move:
                if (in_subpath) {
                    expect(has_segment, "subpath must contain at least one draw command before next move");
                    ++open_count;
                }
                expect(in_safe_bounds(cmd.p1), "move point out of safe bounds or non-finite");
                expect(is_zero(cmd.p2) && is_zero(cmd.p3), "move unused points must be zero");
                in_subpath = true;
                has_segment = false;
                break;

            case lf::ui::PathVerb::line:
                expect(in_subpath, "line must appear inside a subpath");
                expect(in_safe_bounds(cmd.p1), "line point out of safe bounds or non-finite");
                expect(is_zero(cmd.p2) && is_zero(cmd.p3), "line unused points must be zero");
                has_segment = true;
                break;

            case lf::ui::PathVerb::quadratic:
                expect(in_subpath, "quadratic must appear inside a subpath");
                expect(in_safe_bounds(cmd.p1) && in_safe_bounds(cmd.p2),
                       "quadratic control/end point out of safe bounds or non-finite");
                expect(is_zero(cmd.p3), "quadratic unused point must be zero");
                has_segment = true;
                break;

            case lf::ui::PathVerb::cubic:
                expect(in_subpath, "cubic must appear inside a subpath");
                expect(in_safe_bounds(cmd.p1) && in_safe_bounds(cmd.p2) && in_safe_bounds(cmd.p3),
                       "cubic control/end point out of safe bounds or non-finite");
                has_segment = true;
                break;

            case lf::ui::PathVerb::close:
                expect(in_subpath, "close must follow an open subpath");
                expect(has_segment, "cannot close an empty subpath");
                expect(is_zero(cmd.p1) && is_zero(cmd.p2) && is_zero(cmd.p3),
                       "close unused points must be zero");
                in_subpath = false;
                has_segment = false;
                ++closed_count;
                break;
        }
    }

    if (in_subpath) {
        expect(has_segment, "trailing subpath must contain at least one draw command");
        ++open_count;
    }

    expect(closed_count == meta.closed_subpath_count, "closed_subpath_count mismatch");
    expect(open_count == meta.open_subpath_count, "open_subpath_count mismatch");

    if (meta.paint_mode == lf::ui::PaintMode::fill) {
        expect(meta.closed_subpath_count > 0 && meta.open_subpath_count == 0,
               "fill icon must contain only closed subpaths");
        expect(meta.stroke_width_dip == 0.0f, "fill icon stroke_width_dip must be zero");
    } else {
        expect(meta.stroke_width_dip > 0.0f && std::isfinite(meta.stroke_width_dip),
               "stroke icon stroke_width_dip must be positive and finite");
    }
}

void test_constexpr_contract() {
    constexpr auto fav = lf::ui::icon_path(lf::ui::IconId::favorite, lf::ui::IconVariant::default_state);
    constexpr auto fav_meta = lf::ui::icon_meta(lf::ui::IconId::favorite, lf::ui::IconVariant::active);
    static_assert(!fav.empty());
    static_assert(fav_meta.paint_mode == lf::ui::PaintMode::fill);
    static_assert(lf::ui::is_variant_supported(lf::ui::IconId::volume, lf::ui::IconVariant::muted));
    static_assert(!lf::ui::is_variant_supported(lf::ui::IconId::favorite, lf::ui::IconVariant::muted));
    static_assert(lf::ui::icon_path(lf::ui::IconId::collapse).data() ==
                  lf::ui::icon_path(lf::ui::IconId::collapse, lf::ui::IconVariant::default_state).data());
}

void test_all_enum_combinations_and_fallbacks() {
    for (const auto id : lf::ui::kAllIconIds) {
        for (const auto variant : lf::ui::kAllIconVariants) {
            validate_path(id, variant);
            const auto meta = lf::ui::icon_meta(id, variant);
            expect(meta.id == id, "valid icon id must be preserved");
            expect(meta.fallback_applied == !lf::ui::is_variant_supported(id, variant),
                   "fallback_applied must match is_variant_supported");
            if (meta.fallback_applied) {
                const auto fallback_path = lf::ui::icon_path(id, lf::ui::IconVariant::default_state);
                expect(paths_equal(lf::ui::icon_path(id, variant), fallback_path),
                       "unsupported variant must fall back to default path for the same icon");
            }
        }
    }

    // 默认变体别名一致性
    expect(paths_equal(lf::ui::icon_path(lf::ui::IconId::mode, lf::ui::IconVariant::default_state),
                       lf::ui::icon_path(lf::ui::IconId::mode, lf::ui::IconVariant::list_loop)),
           "mode default_state must match list_loop");
    expect(paths_equal(lf::ui::icon_path(lf::ui::IconId::volume, lf::ui::IconVariant::default_state),
                       lf::ui::icon_path(lf::ui::IconId::volume, lf::ui::IconVariant::volume_high)),
           "volume default_state must match volume_high");

    // 显式验证未支持组合触发回退
    expect(lf::ui::icon_meta(lf::ui::IconId::favorite, lf::ui::IconVariant::muted).fallback_applied,
           "favorite+muted must set fallback_applied");
    expect(lf::ui::icon_meta(lf::ui::IconId::queue, lf::ui::IconVariant::shuffle).fallback_applied,
           "queue+shuffle must set fallback_applied");
    expect(lf::ui::icon_meta(lf::ui::IconId::collapse, lf::ui::IconVariant::volume_low).fallback_applied,
           "collapse+volume_low must set fallback_applied");

    // 非法枚举值防御
    const auto bad_id = static_cast<lf::ui::IconId>(255);
    const auto bad_variant = static_cast<lf::ui::IconVariant>(255);
    const auto bad_path = lf::ui::icon_path(bad_id, bad_variant);
    const auto bad_meta = lf::ui::icon_meta(bad_id, bad_variant);
    expect(bad_meta.fallback_applied, "invalid enum must set fallback_applied");
    expect(bad_meta.id == lf::ui::IconId::favorite &&
               bad_meta.resolved_variant == lf::ui::IconVariant::default_state,
           "invalid icon id must fall back to favorite default_state");
    expect(paths_equal(bad_path, lf::ui::icon_path(lf::ui::IconId::favorite)),
           "invalid icon id path must match favorite default_state");
}

void test_distinct_states_and_icons() {
    using lf::ui::IconId;
    using lf::ui::IconVariant;

    // 收藏：空心 vs 实心（几何与绘制模式均不同）
    expect(!paths_equal(lf::ui::icon_path(IconId::favorite, IconVariant::default_state),
                        lf::ui::icon_path(IconId::favorite, IconVariant::active)),
           "favorite default and active geometry must differ");
    expect(lf::ui::icon_meta(IconId::favorite, IconVariant::default_state).paint_mode == lf::ui::PaintMode::stroke,
           "favorite default must be stroked");
    expect(lf::ui::icon_meta(IconId::favorite, IconVariant::active).paint_mode == lf::ui::PaintMode::fill,
           "favorite active must be filled");

    // 播放模式：五种模式两两可辨
    constexpr std::array<IconVariant, 5> modes{
        IconVariant::list_loop,
        IconVariant::single_loop,
        IconVariant::shuffle,
        IconVariant::endless,
        IconVariant::stop_after_current,
    };
    for (std::size_t i = 0; i < modes.size(); ++i) {
        expect(lf::ui::is_variant_supported(IconId::mode, modes[i]), "mode variant must be supported");
        for (std::size_t j = i + 1; j < modes.size(); ++j) {
            expect(!paths_equal(lf::ui::icon_path(IconId::mode, modes[i]),
                                lf::ui::icon_path(IconId::mode, modes[j])),
                   "mode variants must be geometrically distinct");
        }
    }

    // 队列：默认 vs 激活
    expect(!paths_equal(lf::ui::icon_path(IconId::queue, IconVariant::default_state),
                        lf::ui::icon_path(IconId::queue, IconVariant::active)),
           "queue default and active geometry must differ");

    // 音量：静音 / 低 / 中 / 高 四档两两可辨，且扬声器本体前 9 条命令完全重合避免跳动
    constexpr std::array<IconVariant, 4> volumes{
        IconVariant::muted,
        IconVariant::volume_low,
        IconVariant::volume_medium,
        IconVariant::volume_high,
    };
    const auto base_speaker = lf::ui::icon_path(IconId::volume, IconVariant::muted).first(9);
    for (std::size_t i = 0; i < volumes.size(); ++i) {
        const auto p = lf::ui::icon_path(IconId::volume, volumes[i]);
        expect(paths_equal(p.first(9), base_speaker),
               "volume speaker silhouette must stay fixed across volume levels");
        for (std::size_t j = i + 1; j < volumes.size(); ++j) {
            expect(!paths_equal(p, lf::ui::icon_path(IconId::volume, volumes[j])),
                   "volume variants must be geometrically distinct");
        }
    }

    // 收起 vs 已收起（展开）
    expect(!paths_equal(lf::ui::icon_path(IconId::collapse, IconVariant::default_state),
                        lf::ui::icon_path(IconId::collapse, IconVariant::collapsed)),
           "collapse default and collapsed geometry must differ");

    // 五类图标默认态两两不同
    for (std::size_t i = 0; i < lf::ui::kAllIconIds.size(); ++i) {
        for (std::size_t j = i + 1; j < lf::ui::kAllIconIds.size(); ++j) {
            expect(!paths_equal(lf::ui::icon_path(lf::ui::kAllIconIds[i]),
                                lf::ui::icon_path(lf::ui::kAllIconIds[j])),
                   "distinct icon ids must produce distinct default paths");
        }
    }
}

void test_path_verb_coverage() {
    bool saw_move = false, saw_line = false, saw_quad = false, saw_cubic = false, saw_close = false;
    for (const auto id : lf::ui::kAllIconIds) {
        for (const auto variant : lf::ui::kAllIconVariants) {
            for (const auto& cmd : lf::ui::icon_path(id, variant)) {
                saw_move |= (cmd.verb == lf::ui::PathVerb::move);
                saw_line |= (cmd.verb == lf::ui::PathVerb::line);
                saw_quad |= (cmd.verb == lf::ui::PathVerb::quadratic);
                saw_cubic |= (cmd.verb == lf::ui::PathVerb::cubic);
                saw_close |= (cmd.verb == lf::ui::PathVerb::close);
            }
        }
    }
    expect(saw_move && saw_line && saw_quad && saw_cubic && saw_close,
           "all five PathVerb kinds should be exercised");
}

void test_static_borrowed_span_stability() {
    const auto a = lf::ui::icon_path(lf::ui::IconId::volume, lf::ui::IconVariant::muted);
    const auto b = lf::ui::icon_path(lf::ui::IconId::volume, lf::ui::IconVariant::muted);
    expect(a.data() == b.data() && a.size() == b.size(),
           "icon_path must return stable borrowed static storage");
}

} // namespace

int main() {
    test_constexpr_contract();
    test_all_enum_combinations_and_fallbacks();
    test_distinct_states_and_icons();
    test_path_verb_coverage();
    test_static_borrowed_span_stability();

    if (failures != 0) {
        std::cerr << failures << " check(s) failed.\n";
        return EXIT_FAILURE;
    }
    std::cout << "ui_island_icons_test: all checks passed.\n";
    return EXIT_SUCCESS;
}
