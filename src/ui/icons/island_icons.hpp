#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <span>

namespace lf::ui {

// 固定 24×24 DIP 设计网格；所有坐标及贝塞尔控制点均落在 [kIconSafeMargin, kIconGridSize - kIconSafeMargin] 内，
// 确保描边半宽（默认 0.875 DIP）及圆头端点在 100%/125%/150% DPI 下均不越界裁剪。
inline constexpr float kIconGridSize = 24.0f;
inline constexpr float kIconSafeMargin = 2.0f;
inline constexpr float kIconDefaultStrokeWidth = 1.75f;

// 浮岛五个尾部控件（顺序与 ListenFree 既有布局一致：收藏、播放模式、队列、音量、收起）。
enum class IconId : std::uint8_t {
    favorite = 0,
    mode = 1,
    queue = 2,
    volume = 3,
    collapse = 4,
};

// 各控件的可辨状态变体；未与指定 IconId 匹配的变体会显式回退到该控件的默认变体。
enum class IconVariant : std::uint8_t {
    default_state = 0,
    active = 1,
    muted = 2,
    volume_low = 3,
    volume_medium = 4,
    volume_high = 5,
    list_loop = 6,
    single_loop = 7,
    shuffle = 8,
    endless = 9,
    stop_after_current = 10,
    collapsed = 11,
};

inline constexpr std::array<IconId, 5> kAllIconIds{
    IconId::favorite,
    IconId::mode,
    IconId::queue,
    IconId::volume,
    IconId::collapse,
};

inline constexpr std::array<IconVariant, 12> kAllIconVariants{
    IconVariant::default_state,
    IconVariant::active,
    IconVariant::muted,
    IconVariant::volume_low,
    IconVariant::volume_medium,
    IconVariant::volume_high,
    IconVariant::list_loop,
    IconVariant::single_loop,
    IconVariant::shuffle,
    IconVariant::endless,
    IconVariant::stop_after_current,
    IconVariant::collapsed,
};

// 路径命令动词；close 不携带坐标（p1/p2/p3 固定为 0）。
enum class PathVerb : std::uint8_t {
    move = 0,
    line = 1,
    quadratic = 2,
    cubic = 3,
    close = 4,
};

struct Point2f {
    float x{};
    float y{};

    constexpr bool operator==(const Point2f&) const noexcept = default;
};

struct PathCommand {
    PathVerb verb{PathVerb::move};
    Point2f p1{}; // move/line 终点；quadratic/cubic 第一控制点；close 为 {0, 0}
    Point2f p2{}; // quadratic 终点；cubic 第二控制点；其余为 {0, 0}
    Point2f p3{}; // cubic 终点；其余为 {0, 0}

    constexpr bool operator==(const PathCommand&) const noexcept = default;
};

// 绘制意图：所有子路径均采用统一模式，简化 Direct2D 适配器映射（无需逐段切换画刷）。
enum class PaintMode : std::uint8_t {
    stroke = 0, // 所有子路径使用 D2D1_FIGURE_BEGIN_HOLLOW + DrawGeometry
    fill = 1,   // 所有闭合子路径使用 D2D1_FIGURE_BEGIN_FILLED + FillGeometry
};

enum class CapStyle : std::uint8_t {
    round = 0,
};

enum class JoinStyle : std::uint8_t {
    round = 0,
};

struct IconMeta {
    IconId id{IconId::favorite};
    IconVariant resolved_variant{IconVariant::default_state};
    bool fallback_applied{false}; // true 表示传入了未支持的变体或非法枚举，已回退到安全默认路径
    PaintMode paint_mode{PaintMode::stroke};
    float stroke_width_dip{kIconDefaultStrokeWidth}; // fill 模式下为 0.0f
    CapStyle cap_style{CapStyle::round};
    JoinStyle join_style{JoinStyle::round};
    std::size_t closed_subpath_count{0};
    std::size_t open_subpath_count{0};
};

namespace detail {

constexpr PathCommand move_to(float x, float y) noexcept {
    return PathCommand{PathVerb::move, {x, y}, {}, {}};
}

constexpr PathCommand line_to(float x, float y) noexcept {
    return PathCommand{PathVerb::line, {x, y}, {}, {}};
}

constexpr PathCommand quad_to(float cx, float cy, float x, float y) noexcept {
    return PathCommand{PathVerb::quadratic, {cx, cy}, {x, y}, {}};
}

constexpr PathCommand cubic_to(float c1x, float c1y, float c2x, float c2y, float x, float y) noexcept {
    return PathCommand{PathVerb::cubic, {c1x, c1y}, {c2x, c2y}, {x, y}};
}

constexpr PathCommand close_path() noexcept {
    return PathCommand{PathVerb::close, {}, {}, {}};
}

struct SubpathCounts {
    std::size_t closed{0};
    std::size_t open{0};
};

constexpr SubpathCounts count_subpaths(std::span<const PathCommand> commands) noexcept {
    SubpathCounts counts{};
    bool in_subpath = false;
    for (const auto& cmd : commands) {
        if (cmd.verb == PathVerb::move) {
            if (in_subpath) {
                ++counts.open;
            }
            in_subpath = true;
        } else if (cmd.verb == PathVerb::close) {
            if (in_subpath) {
                ++counts.closed;
                in_subpath = false;
            }
        }
    }
    if (in_subpath) {
        ++counts.open;
    }
    return counts;
}

// 1. 收藏：空心心形（1 条闭合子路径，描边）
inline constexpr std::array<PathCommand, 8> kFavoriteDefault{
    move_to(12.00f, 20.00f),
    cubic_to(9.60f, 18.20f, 3.50f, 14.30f, 3.50f, 9.75f),
    cubic_to(3.50f, 6.20f, 6.20f, 4.25f, 8.85f, 4.25f),
    cubic_to(10.35f, 4.25f, 11.45f, 5.20f, 12.00f, 6.55f),
    cubic_to(12.55f, 5.20f, 13.65f, 4.25f, 15.15f, 4.25f),
    cubic_to(17.80f, 4.25f, 20.50f, 6.20f, 20.50f, 9.75f),
    cubic_to(20.50f, 14.30f, 14.40f, 18.20f, 12.00f, 20.00f),
    close_path(),
};

// 1b. 收藏激活态：实心心形（1 条闭合子路径，外扩约 0.55–0.75 DIP 以匹配空心描边的视觉外轮廓体量）
inline constexpr std::array<PathCommand, 8> kFavoriteActive{
    move_to(12.00f, 20.75f),
    cubic_to(9.35f, 18.75f, 2.75f, 14.60f, 2.75f, 9.70f),
    cubic_to(2.75f, 5.75f, 5.75f, 3.55f, 8.75f, 3.55f),
    cubic_to(10.35f, 3.55f, 11.45f, 4.50f, 12.00f, 5.95f),
    cubic_to(12.55f, 4.50f, 13.65f, 3.55f, 15.25f, 3.55f),
    cubic_to(18.25f, 3.55f, 21.25f, 5.75f, 21.25f, 9.70f),
    cubic_to(21.25f, 14.60f, 14.65f, 18.75f, 12.00f, 20.75f),
    close_path(),
};

// 2a. 播放模式：列表循环（4 条开放子路径，描边；中心对称圆角双轨与箭头）
inline constexpr std::array<PathCommand, 14> kModeListLoop{
    move_to(4.00f, 11.00f),
    line_to(4.00f, 9.50f),
    quad_to(4.00f, 6.50f, 7.00f, 6.50f),
    line_to(19.00f, 6.50f),
    move_to(16.50f, 4.00f),
    line_to(19.00f, 6.50f),
    line_to(16.50f, 9.00f),
    move_to(20.00f, 13.00f),
    line_to(20.00f, 14.50f),
    quad_to(20.00f, 17.50f, 17.00f, 17.50f),
    line_to(5.00f, 17.50f),
    move_to(7.50f, 20.00f),
    line_to(5.00f, 17.50f),
    line_to(7.50f, 15.00f),
};

// 2b. 播放模式：单曲循环（5 条开放子路径，描边；外框与 list_loop 完全重合避免切换跳动，中心为原创 "1"）
inline constexpr std::array<PathCommand, 17> kModeSingleLoop{
    move_to(4.00f, 11.00f),
    line_to(4.00f, 9.50f),
    quad_to(4.00f, 6.50f, 7.00f, 6.50f),
    line_to(19.00f, 6.50f),
    move_to(16.50f, 4.00f),
    line_to(19.00f, 6.50f),
    line_to(16.50f, 9.00f),
    move_to(20.00f, 13.00f),
    line_to(20.00f, 14.50f),
    quad_to(20.00f, 17.50f, 17.00f, 17.50f),
    line_to(5.00f, 17.50f),
    move_to(7.50f, 20.00f),
    line_to(5.00f, 17.50f),
    line_to(7.50f, 15.00f),
    move_to(10.85f, 10.90f),
    line_to(12.20f, 9.75f),
    line_to(12.20f, 14.25f),
};

// 2c. 播放模式：随机播放（4 条开放子路径，描边；中心 (12, 12) 呈约 45° 对称交叉 S 曲线）
inline constexpr std::array<PathCommand, 14> kModeShuffle{
    move_to(4.00f, 6.50f),
    line_to(6.60f, 6.50f),
    cubic_to(11.00f, 6.50f, 13.00f, 17.50f, 17.40f, 17.50f),
    line_to(19.50f, 17.50f),
    move_to(17.00f, 15.00f),
    line_to(19.50f, 17.50f),
    line_to(17.00f, 20.00f),
    move_to(4.00f, 17.50f),
    line_to(6.60f, 17.50f),
    cubic_to(11.00f, 17.50f, 13.00f, 6.50f, 17.40f, 6.50f),
    line_to(19.50f, 6.50f),
    move_to(17.00f, 4.00f),
    line_to(19.50f, 6.50f),
    line_to(17.00f, 9.00f),
};

// 2d. 播放模式：无尽模式（1 条闭合子路径，描边；双环连续 ∞ 曲线，中心共线 G1 交叉）
inline constexpr std::array<PathCommand, 10> kModeEndless{
    move_to(12.00f, 12.00f),
    cubic_to(14.20f, 9.00f, 16.00f, 7.60f, 17.80f, 7.60f),
    cubic_to(19.65f, 7.60f, 21.00f, 9.50f, 21.00f, 12.00f),
    cubic_to(21.00f, 14.50f, 19.65f, 16.40f, 17.80f, 16.40f),
    cubic_to(16.00f, 16.40f, 14.20f, 15.00f, 12.00f, 12.00f),
    cubic_to(9.80f, 9.00f, 8.00f, 7.60f, 6.20f, 7.60f),
    cubic_to(4.35f, 7.60f, 3.00f, 9.50f, 3.00f, 12.00f),
    cubic_to(3.00f, 14.50f, 4.35f, 16.40f, 6.20f, 16.40f),
    cubic_to(8.00f, 16.40f, 9.80f, 15.00f, 12.00f, 12.00f),
    close_path(),
};

// 2e. 播放模式：播完当前停止（1 条闭合子路径，描边；居中圆角方形 [6.0, 18.0]，圆角半径 2.5，k*r≈1.38）
inline constexpr std::array<PathCommand, 10> kModeStopAfterCurrent{
    move_to(8.50f, 6.00f),
    line_to(15.50f, 6.00f),
    cubic_to(16.88f, 6.00f, 18.00f, 7.12f, 18.00f, 8.50f),
    line_to(18.00f, 15.50f),
    cubic_to(18.00f, 16.88f, 16.88f, 18.00f, 15.50f, 18.00f),
    line_to(8.50f, 18.00f),
    cubic_to(7.12f, 18.00f, 6.00f, 16.88f, 6.00f, 15.50f),
    line_to(6.00f, 8.50f),
    cubic_to(6.00f, 7.12f, 7.12f, 6.00f, 8.50f, 6.00f),
    close_path(),
};

// 3a. 队列默认态：首行播放三角指示（闭合描边）+ 三条横线（3 条开放描边），区别于菜单图标 ≡
inline constexpr std::array<PathCommand, 10> kQueueDefault{
    move_to(4.25f, 5.25f),
    line_to(7.50f, 7.00f),
    line_to(4.25f, 8.75f),
    close_path(),
    move_to(10.75f, 7.00f),
    line_to(19.75f, 7.00f),
    move_to(4.25f, 12.00f),
    line_to(19.75f, 12.00f),
    move_to(4.25f, 17.00f),
    line_to(19.75f, 17.00f),
};

// 3b. 队列激活态：圆角卡片外框（闭合描边，[4.0, 20.0]×[4.5, 19.5]，r=2.75，k*r≈1.52）+ 三条居中列表横线（开放描边）
inline constexpr std::array<PathCommand, 16> kQueueActive{
    move_to(6.75f, 4.50f),
    line_to(17.25f, 4.50f),
    cubic_to(18.77f, 4.50f, 20.00f, 5.73f, 20.00f, 7.25f),
    line_to(20.00f, 16.75f),
    cubic_to(20.00f, 18.27f, 18.77f, 19.50f, 17.25f, 19.50f),
    line_to(6.75f, 19.50f),
    cubic_to(5.23f, 19.50f, 4.00f, 18.27f, 4.00f, 16.75f),
    line_to(4.00f, 7.25f),
    cubic_to(4.00f, 5.73f, 5.23f, 4.50f, 6.75f, 4.50f),
    close_path(),
    move_to(7.50f, 8.50f),
    line_to(16.50f, 8.50f),
    move_to(7.50f, 12.00f),
    line_to(16.50f, 12.00f),
    move_to(7.50f, 15.50f),
    line_to(13.50f, 15.50f),
};

// 4a. 音量静音态：固定扬声器本体（1 条闭合描边）+ 右侧交叉叉号（2 条开放描边）
inline constexpr std::array<PathCommand, 13> kVolumeMuted{
    move_to(3.25f, 10.25f),
    quad_to(3.25f, 9.00f, 4.50f, 9.00f),
    line_to(6.50f, 9.00f),
    line_to(10.75f, 5.25f),
    line_to(10.75f, 18.75f),
    line_to(6.50f, 15.00f),
    line_to(4.50f, 15.00f),
    quad_to(3.25f, 15.00f, 3.25f, 13.75f),
    close_path(),
    move_to(14.25f, 9.25f),
    line_to(19.75f, 14.75f),
    move_to(19.75f, 9.25f),
    line_to(14.25f, 14.75f),
};

// 4b. 音量低：扬声器本体 + 1 条圆弧（圆心 (10.5, 12.0)，r=3.25，±45° 精确圆弧贝塞尔）
inline constexpr std::array<PathCommand, 11> kVolumeLow{
    move_to(3.25f, 10.25f),
    quad_to(3.25f, 9.00f, 4.50f, 9.00f),
    line_to(6.50f, 9.00f),
    line_to(10.75f, 5.25f),
    line_to(10.75f, 18.75f),
    line_to(6.50f, 15.00f),
    line_to(4.50f, 15.00f),
    quad_to(3.25f, 15.00f, 3.25f, 13.75f),
    close_path(),
    move_to(12.80f, 9.70f),
    cubic_to(14.07f, 10.97f, 14.07f, 13.03f, 12.80f, 14.30f),
};

// 4c. 音量中：扬声器本体 + 2 条同心圆弧（r=3.25, 6.25）
inline constexpr std::array<PathCommand, 13> kVolumeMedium{
    move_to(3.25f, 10.25f),
    quad_to(3.25f, 9.00f, 4.50f, 9.00f),
    line_to(6.50f, 9.00f),
    line_to(10.75f, 5.25f),
    line_to(10.75f, 18.75f),
    line_to(6.50f, 15.00f),
    line_to(4.50f, 15.00f),
    quad_to(3.25f, 15.00f, 3.25f, 13.75f),
    close_path(),
    move_to(12.80f, 9.70f),
    cubic_to(14.07f, 10.97f, 14.07f, 13.03f, 12.80f, 14.30f),
    move_to(14.92f, 7.58f),
    cubic_to(17.36f, 10.02f, 17.36f, 13.98f, 14.92f, 16.42f),
};

// 4d. 音量高（默认态）：扬声器本体 + 3 条同心圆弧（r=3.25, 6.25, 9.25）
inline constexpr std::array<PathCommand, 15> kVolumeHigh{
    move_to(3.25f, 10.25f),
    quad_to(3.25f, 9.00f, 4.50f, 9.00f),
    line_to(6.50f, 9.00f),
    line_to(10.75f, 5.25f),
    line_to(10.75f, 18.75f),
    line_to(6.50f, 15.00f),
    line_to(4.50f, 15.00f),
    quad_to(3.25f, 15.00f, 3.25f, 13.75f),
    close_path(),
    move_to(12.80f, 9.70f),
    cubic_to(14.07f, 10.97f, 14.07f, 13.03f, 12.80f, 14.30f),
    move_to(14.92f, 7.58f),
    cubic_to(17.36f, 10.02f, 17.36f, 13.98f, 14.92f, 16.42f),
    move_to(17.04f, 5.46f),
    cubic_to(20.65f, 9.07f, 20.65f, 14.93f, 17.04f, 18.54f),
};

// 5a. 收起（默认态，浮岛展开时显示，点击向下收起）：1 条开放描边
inline constexpr std::array<PathCommand, 3> kCollapseDefault{
    move_to(5.50f, 9.00f),
    line_to(12.00f, 15.50f),
    line_to(18.50f, 9.00f),
};

// 5b. 已收起态（浮岛收起时显示，点击向上展开）：1 条开放描边，与默认态关于 y=12 镜像
inline constexpr std::array<PathCommand, 3> kCollapseCollapsed{
    move_to(5.50f, 15.00f),
    line_to(12.00f, 8.50f),
    line_to(18.50f, 15.00f),
};

struct Resolution {
    IconId id{IconId::favorite};
    IconVariant variant{IconVariant::default_state};
    bool fallback_applied{false};
};

constexpr Resolution resolve(IconId id, IconVariant variant) noexcept {
    switch (id) {
        case IconId::favorite:
            if (variant == IconVariant::default_state || variant == IconVariant::active) {
                return {IconId::favorite, variant, false};
            }
            return {IconId::favorite, IconVariant::default_state, true};

        case IconId::mode:
            if (variant == IconVariant::default_state || variant == IconVariant::list_loop) {
                return {IconId::mode, IconVariant::list_loop, false};
            }
            if (variant == IconVariant::single_loop || variant == IconVariant::shuffle ||
                variant == IconVariant::endless || variant == IconVariant::stop_after_current) {
                return {IconId::mode, variant, false};
            }
            return {IconId::mode, IconVariant::list_loop, true};

        case IconId::queue:
            if (variant == IconVariant::default_state || variant == IconVariant::active) {
                return {IconId::queue, variant, false};
            }
            return {IconId::queue, IconVariant::default_state, true};

        case IconId::volume:
            if (variant == IconVariant::default_state || variant == IconVariant::volume_high) {
                return {IconId::volume, IconVariant::volume_high, false};
            }
            if (variant == IconVariant::muted || variant == IconVariant::volume_low ||
                variant == IconVariant::volume_medium) {
                return {IconId::volume, variant, false};
            }
            return {IconId::volume, IconVariant::volume_high, true};

        case IconId::collapse:
            if (variant == IconVariant::default_state || variant == IconVariant::collapsed) {
                return {IconId::collapse, variant, false};
            }
            return {IconId::collapse, IconVariant::default_state, true};
    }
    // 非法枚举值安全回退至空心收藏图标并标记 fallback_applied。
    return {IconId::favorite, IconVariant::default_state, true};
}

constexpr std::span<const PathCommand> lookup_resolved_path(IconId id, IconVariant resolved) noexcept {
    switch (id) {
        case IconId::favorite:
            return resolved == IconVariant::active
                       ? std::span<const PathCommand>{kFavoriteActive}
                       : std::span<const PathCommand>{kFavoriteDefault};
        case IconId::mode:
            switch (resolved) {
                case IconVariant::single_loop:
                    return kModeSingleLoop;
                case IconVariant::shuffle:
                    return kModeShuffle;
                case IconVariant::endless:
                    return kModeEndless;
                case IconVariant::stop_after_current:
                    return kModeStopAfterCurrent;
                case IconVariant::default_state:
                case IconVariant::list_loop:
                default:
                    return kModeListLoop;
            }
        case IconId::queue:
            return resolved == IconVariant::active
                       ? std::span<const PathCommand>{kQueueActive}
                       : std::span<const PathCommand>{kQueueDefault};
        case IconId::volume:
            switch (resolved) {
                case IconVariant::muted:
                    return kVolumeMuted;
                case IconVariant::volume_low:
                    return kVolumeLow;
                case IconVariant::volume_medium:
                    return kVolumeMedium;
                case IconVariant::default_state:
                case IconVariant::volume_high:
                default:
                    return kVolumeHigh;
            }
        case IconId::collapse:
            return resolved == IconVariant::collapsed
                       ? std::span<const PathCommand>{kCollapseCollapsed}
                       : std::span<const PathCommand>{kCollapseDefault};
    }
    return kFavoriteDefault;
}

} // namespace detail

// 查询 (id, variant) 实际解析后的规范变体与是否发生回退。
constexpr bool is_variant_supported(IconId id, IconVariant variant) noexcept {
    return !detail::resolve(id, variant).fallback_applied;
}

// 返回借用的静态只读路径 span（程序生命周期内有效，零堆分配，绝不返回空 span）。
constexpr std::span<const PathCommand> icon_path(
    IconId id, IconVariant variant = IconVariant::default_state) noexcept {
    const auto r = detail::resolve(id, variant);
    return detail::lookup_resolved_path(r.id, r.variant);
}

// 返回与 icon_path 一一对应的绘制元数据（描边/实心意图、线宽、端点/转角、闭合/开放子路径数）。
constexpr IconMeta icon_meta(
    IconId id, IconVariant variant = IconVariant::default_state) noexcept {
    const auto r = detail::resolve(id, variant);
    const auto path = detail::lookup_resolved_path(r.id, r.variant);
    const auto counts = detail::count_subpaths(path);
    const bool is_filled = (r.id == IconId::favorite && r.variant == IconVariant::active);
    return IconMeta{
        .id = r.id,
        .resolved_variant = r.variant,
        .fallback_applied = r.fallback_applied,
        .paint_mode = is_filled ? PaintMode::fill : PaintMode::stroke,
        .stroke_width_dip = is_filled ? 0.0f : kIconDefaultStrokeWidth,
        .cap_style = CapStyle::round,
        .join_style = JoinStyle::round,
        .closed_subpath_count = counts.closed,
        .open_subpath_count = counts.open,
    };
}

} // namespace lf::ui
