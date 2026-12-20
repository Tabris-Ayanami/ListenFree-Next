# 浮岛五个尾部控件矢量图标（`lf::ui`）

> 本文档对应 `src/ui/icons/island_icons.hpp` 与独立测试 `tests/ui_island_icons_test.cpp`。本模块仅交付原创设备无关的 `24×24 DIP` 矢量路径与元信息描述，**尚未接入** `src/renderer.cpp`、`CMakeLists.txt` 或应用界面；绘制、点击热区、交互顺序与 DPI 变换由 Dot 的适配器负责。

## 1. 边界与设计原则

- **控件顺序与热区不变**：保留 ListenFree 既有浮岛尾部顺序——收藏、播放模式、队列、音量、收起（只读参考 `src/renderer.cpp` 与旧版 `FloatingPlayer.qml` / `AppTheme.qml`）。
- **完全原创、零外部资产**：仅使用纯 C++23 标准库静态路径数组，不依赖字体字符、不复制 SF Symbols、不引入第三方 SVG 库或外部图像文件。
- **固定 `24×24 DIP` 设计网格**：所有端点与贝塞尔控制点严格落在安全区 `[2.0, 22.0] × [2.0, 22.0]` 内，确保默认 `1.75 DIP` 圆头描边（半宽 `0.875 DIP`）及圆角转折在各缩放比例下均不越界裁剪。
- **零分配与借用语义**：`icon_path(IconId, IconVariant) noexcept` 为 `constexpr`，返回指向 `inline constexpr std::array<PathCommand, N>` 的只读 `std::span<const PathCommand>`，生命周期覆盖整个程序运行期，无堆分配、无异常路径。

## 2. 绘制意图与子路径规范

所有图标统一采用单一 `PaintMode`（`stroke` 或 `fill`），降低 Direct2D 适配器映射复杂度；描边图标推荐圆头端点（`D2D1_CAP_STYLE_ROUND`）与圆角连接（`D2D1_LINE_JOIN_ROUND`）。

| 控件 (`IconId`) | 变体 (`IconVariant`) | 绘制模式 | 建议线宽 (DIP) | 闭合 / 开放子路径 | 几何与语义说明 |
| --- | --- | --- | --- | --- | --- |
| `favorite` | `default_state` | `stroke` | `1.75` | `1 / 0` | 空心对称心形轮廓（闭合描边，未收藏） |
| `favorite` | `active` | `fill` | `0.0` | `1 / 0` | 实心心形（外扩 `0.55–0.75 DIP` 以匹配空心描边的视觉外轮廓体量，已收藏） |
| `mode` | `list_loop`（`default_state` 别名） | `stroke` | `1.75` | `0 / 4` | 中心对称圆角双轨与双向箭头（列表循环） |
| `mode` | `single_loop` | `stroke` | `1.75` | `0 / 5` | 外轨与 `list_loop` 完全重合避免切换跳动，中心为原创 `"1"` 折线（单曲循环） |
| `mode` | `shuffle` | `stroke` | `1.75` | `0 / 4` | 在 `(12, 12)` 处呈约 `45°` 对称交叉的 S 曲线双箭头（随机播放） |
| `mode` | `endless` | `stroke` | `1.75` | `1 / 0` | 双环连续 `∞` 曲线，中心共线 `G¹` 交叉（无尽模式，长按触发） |
| `mode` | `stop_after_current` | `stroke` | `1.75` | `1 / 0` | 居中圆角方形 `[6.0, 18.0]`（圆角 `2.5 DIP`），对应旧版 `stopAfterCurrent`（播完当前停止） |
| `queue` | `default_state` | `stroke` | `1.75` | `1 / 3` | 首行左侧小播放三角（闭合描边）+ 三条横线（区别于普通菜单图标 `≡`） |
| `queue` | `active` | `stroke` | `1.75` | `1 / 3` | 圆角卡片外框 `[4.0, 20.0]×[4.5, 19.5]`（圆角 `2.75 DIP`）+ 三条居中列表横线（队列展开态） |
| `volume` | `muted` | `stroke` | `1.75` | `1 / 2` | 固定扬声器本体 + 右侧交叉叉号（静音） |
| `volume` | `volume_low` | `stroke` | `1.75` | `1 / 1` | 固定扬声器本体 + 1 条 `±45°` 同心圆弧（`r = 3.25`） |
| `volume` | `volume_medium` | `stroke` | `1.75` | `1 / 2` | 固定扬声器本体 + 2 条 `±45°` 同心圆弧（`r = 3.25, 6.25`） |
| `volume` | `volume_high`（`default_state` 别名） | `stroke` | `1.75` | `1 / 3` | 固定扬声器本体 + 3 条 `±45°` 同心圆弧（`r = 3.25, 6.25, 9.25`） |
| `collapse` | `default_state` | `stroke` | `1.75` | `0 / 1` | 向下折角 `⌄`（浮岛展开时点击收起） |
| `collapse` | `collapsed` | `stroke` | `1.75` | `0 / 1` | 向上折角 `⌃`，与默认态关于 `y = 12.0` 镜像（浮岛收起时点击展开） |

> 音量四档（`muted` / `volume_low` / `volume_medium` / `volume_high`）前 9 条命令（扬声器本体）逐字一致，避免拖动滑块或静音切换时图标水平抖动。

### 未支持组合与非法枚举回退规则

| 输入 `IconId` | 支持的 `IconVariant` | 未支持变体回退目标 | `fallback_applied` |
| --- | --- | --- | --- |
| `favorite` | `default_state`, `active` | `default_state` | `true` |
| `mode` | `default_state`, `list_loop`, `single_loop`, `shuffle`, `endless`, `stop_after_current` | `list_loop` | `true` |
| `queue` | `default_state`, `active` | `default_state` | `true` |
| `volume` | `default_state`, `muted`, `volume_low`, `volume_medium`, `volume_high` | `volume_high` | `true` |
| `collapse` | `default_state`, `collapsed` | `default_state` | `true` |
| 非法 `IconId` | 无 | `favorite` / `default_state` | `true` |

`mode + default_state` 与 `volume + default_state` 属于合法别名，因此 `fallback_applied == false`。

### Direct2D 适配器映射建议（供 Dot 接入）

- `PathVerb::move` -> 结束上一开放 figure（若存在），调用 `BeginFigure(p1, meta.paint_mode == PaintMode::fill ? D2D1_FIGURE_BEGIN_FILLED : D2D1_FIGURE_BEGIN_HOLLOW)`。
- `PathVerb::line` -> `AddLine(p1)`。
- `PathVerb::quadratic` -> `AddQuadraticBezier({p1, p2})`。
- `PathVerb::cubic` -> `AddBezier({p1, p2, p3})`。
- `PathVerb::close` -> `EndFigure(D2D1_FIGURE_END_CLOSED)`。
- 遍历结束若仍处于未闭合 figure -> `EndFigure(D2D1_FIGURE_END_OPEN)`。
- 描边模式：`DrawGeometry(geometry, brush, stroke_width, round_stroke_style)`；实心模式：`FillGeometry(geometry, brush)`。

## 3. 100% / 125% / 150% 光学校对说明

下表同时给出 `24×24 DIP`（1:1 渲染）与 ListenFree 浮岛参考图标尺寸 `18×18 DIP`（缩放 `0.75×`，对应旧版 `34 × 0.52 ≈ 17.7 DIP`）的物理像素换算；**实际 Direct2D 锐利度与亚像素抗锯齿仍待 Windows 实机验收**。

| 缩放比例 | 24 DIP 目标像素 | 1.75 DIP 线宽 (px) | 18 DIP 浮岛目标像素 | 缩放后线宽 (px) | 校对建议 |
| --- | --- | --- | --- | --- | --- |
| `100%` (96 DPI) | `24 × 24 px` | `1.75 px` | `18 × 18 px` | `1.31 px` | `18 px` 下建议适配器对 `queue` / `list_loop` 水平横线做半像素中心对齐，或在 `stroke_width` 缩放上轻度补足至 `1.4–1.5 px` 以防细线发虚 |
| `125%` (120 DPI) | `30 × 30 px` | `2.19 px` | `22.5 × 22.5 px` | `1.64 px` | 目标框建议按整像素落位（如 `22×22` 或 `23×23` 居中），避免整体半像素模糊；圆弧间距 `3.0 × 0.75 × 1.25 = 2.81 px` 仍清晰分离 |
| `150%` (144 DPI) | `36 × 36 px` | `2.63 px` | `27 × 27 px` | `1.97 px` | `1.97 px` 接近 `2.0 px` 黄金整数线宽；重点复核 `single_loop` 中心 `"1"` 与上下轨净距及 `queue/default_state` 三角内腔 |

- **光学重心**：`favorite` 心形略微下沉（底尖 `20.0`，顶峰 `4.25`）；`collapse` 默认向下折角顶点略低于中线（`y = 15.5`），收起向上折角关于 `y = 12.0` 镜像（`y = 8.5`）。
- **视觉体量**：`favorite/active` 实心轮廓外扩 `0.55–0.75 DIP`；`queue/active` 外框控制在 `16×15 DIP`，与 `list_loop` 和 `stop_after_current` 保持视觉重量均衡。
- **动态切换稳定性**：`list_loop` ↔ `single_loop` 外轨逐点相同；`volume` 四档扬声器本体逐点相同。

## 4. 原创 SVG 几何预览（仅几何预览，非 D3D 实测）

> **声明**：以下 SVG 路径由 `src/ui/icons/island_icons.hpp` 导出，仅用于核对设备无关几何、对称性与安全边界，**不代表 Windows Direct2D / D3D11 渲染效果或性能验收**。

```text
viewBox="0 0 24 24", 安全区 x/y ∈ [2, 22], 默认 stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"
```

| 图标 / 变体 | 绘制属性 | 精确 SVG `<path d="...">` |
| --- | --- | --- |
| `favorite / default_state` | `fill="none" stroke` | `M12 20 C9.6 18.2 3.5 14.3 3.5 9.75 C3.5 6.2 6.2 4.25 8.85 4.25 C10.35 4.25 11.45 5.2 12 6.55 C12.55 5.2 13.65 4.25 15.15 4.25 C17.8 4.25 20.5 6.2 20.5 9.75 C20.5 14.3 14.4 18.2 12 20 Z` |
| `favorite / active` | `fill stroke="none"` | `M12 20.75 C9.35 18.75 2.75 14.6 2.75 9.7 C2.75 5.75 5.75 3.55 8.75 3.55 C10.35 3.55 11.45 4.5 12 5.95 C12.55 4.5 13.65 3.55 15.25 3.55 C18.25 3.55 21.25 5.75 21.25 9.7 C21.25 14.6 14.65 18.75 12 20.75 Z` |
| `mode / list_loop` | `fill="none" stroke` | `M4 11 L4 9.5 Q4 6.5 7 6.5 L19 6.5 M16.5 4 L19 6.5 L16.5 9 M20 13 L20 14.5 Q20 17.5 17 17.5 L5 17.5 M7.5 20 L5 17.5 L7.5 15` |
| `mode / single_loop` | `fill="none" stroke` | `M4 11 L4 9.5 Q4 6.5 7 6.5 L19 6.5 M16.5 4 L19 6.5 L16.5 9 M20 13 L20 14.5 Q20 17.5 17 17.5 L5 17.5 M7.5 20 L5 17.5 L7.5 15 M10.85 10.9 L12.2 9.75 L12.2 14.25` |
| `mode / shuffle` | `fill="none" stroke` | `M4 6.5 L6.6 6.5 C11 6.5 13 17.5 17.4 17.5 L19.5 17.5 M17 15 L19.5 17.5 L17 20 M4 17.5 L6.6 17.5 C11 17.5 13 6.5 17.4 6.5 L19.5 6.5 M17 4 L19.5 6.5 L17 9` |
| `mode / endless` | `fill="none" stroke` | `M12 12 C14.2 9 16 7.6 17.8 7.6 C19.65 7.6 21 9.5 21 12 C21 14.5 19.65 16.4 17.8 16.4 C16 16.4 14.2 15 12 12 C9.8 9 8 7.6 6.2 7.6 C4.35 7.6 3 9.5 3 12 C3 14.5 4.35 16.4 6.2 16.4 C8 16.4 9.8 15 12 12 Z` |
| `mode / stop_after_current` | `fill="none" stroke` | `M8.5 6 L15.5 6 C16.88 6 18 7.12 18 8.5 L18 15.5 C18 16.88 16.88 18 15.5 18 L8.5 18 C7.12 18 6 16.88 6 15.5 L6 8.5 C6 7.12 7.12 6 8.5 6 Z` |
| `queue / default_state` | `fill="none" stroke` | `M4.25 5.25 L7.5 7 L4.25 8.75 Z M10.75 7 L19.75 7 M4.25 12 L19.75 12 M4.25 17 L19.75 17` |
| `queue / active` | `fill="none" stroke` | `M6.75 4.5 L17.25 4.5 C18.77 4.5 20 5.73 20 7.25 L20 16.75 C20 18.27 18.77 19.5 17.25 19.5 L6.75 19.5 C5.23 19.5 4 18.27 4 16.75 L4 7.25 C4 5.73 5.23 4.5 6.75 4.5 Z M7.5 8.5 L16.5 8.5 M7.5 12 L16.5 12 M7.5 15.5 L13.5 15.5` |
| `volume / muted` | `fill="none" stroke` | `M3.25 10.25 Q3.25 9 4.5 9 L6.5 9 L10.75 5.25 L10.75 18.75 L6.5 15 L4.5 15 Q3.25 15 3.25 13.75 Z M14.25 9.25 L19.75 14.75 M19.75 9.25 L14.25 14.75` |
| `volume / volume_low` | `fill="none" stroke` | `M3.25 10.25 Q3.25 9 4.5 9 L6.5 9 L10.75 5.25 L10.75 18.75 L6.5 15 L4.5 15 Q3.25 15 3.25 13.75 Z M12.8 9.7 C14.07 10.97 14.07 13.03 12.8 14.3` |
| `volume / volume_medium` | `fill="none" stroke` | `M3.25 10.25 Q3.25 9 4.5 9 L6.5 9 L10.75 5.25 L10.75 18.75 L6.5 15 L4.5 15 Q3.25 15 3.25 13.75 Z M12.8 9.7 C14.07 10.97 14.07 13.03 12.8 14.3 M14.92 7.58 C17.36 10.02 17.36 13.98 14.92 16.42` |
| `volume / volume_high` | `fill="none" stroke` | `M3.25 10.25 Q3.25 9 4.5 9 L6.5 9 L10.75 5.25 L10.75 18.75 L6.5 15 L4.5 15 Q3.25 15 3.25 13.75 Z M12.8 9.7 C14.07 10.97 14.07 13.03 12.8 14.3 M14.92 7.58 C17.36 10.02 17.36 13.98 14.92 16.42 M17.04 5.46 C20.65 9.07 20.65 14.93 17.04 18.54` |
| `collapse / default_state` | `fill="none" stroke` | `M5.5 9 L12 15.5 L18.5 9` |
| `collapse / collapsed` | `fill="none" stroke` | `M5.5 15 L12 8.5 L18.5 15` |

## 5. 待 Dot 验收项

- 将 `src/ui/icons/island_icons.hpp` 接入 `src/renderer.cpp` 替换既有 Unicode 字符控件图标，并注册 `tests/ui_island_icons_test.cpp` 至 `CMakeLists.txt`。
- Windows x64（MSVC / MinGW-w64）实机编译与 Direct2D 渲染核验。
- 100% / 125% / 150% DPI、深浅色玻璃与高对比度模式下的实机清晰度、无裁剪、无抖动及点击热区一致验收。
