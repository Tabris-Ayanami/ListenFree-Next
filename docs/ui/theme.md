# 原生 UI 配色与字体角色（`lf::ui` 主题试点）

> **状态说明**：本组件仅提供纯 C++23 配色解析、对比度计算、底衬建议与 DirectWrite 字体角色定义（`src/ui/theme/palette.hpp`），**尚未接入 `src/renderer.cpp`、`shaders/glass.hlsl` 或 `CMakeLists.txt`**。接入与 Windows x64 实机视觉验收由 Dot 单独完成。下文色卡与数值均为合成数据计算预览，不代表 Windows 实机截图或帧率/画质验收结果。

## 参考来源与日期

核对日期：**2026-12-20**。仅链接官方参考文档，不打包或拷贝任何商业字体、图标或截图资产。

- [Apple Support: Use Music MiniPlayer on Mac](https://support.apple.com/guide/music/use-music-miniplayer-mus71d7dcfce/1.6/mac/26) — 页面标注支持版本包含 `macOS 27 Golden Gate` / `macOS Tahoe 26`；参考封面驱动的紧凑高对比控制层级。
- [Apple Support: Use the music player controls on iPad](https://support.apple.com/guide/ipad/use-the-music-player-controls-ipad9a4ba1e8/ipados) — 页面标注支持版本包含 `iPadOS 27` / `iPadOS 26`；参考底部 MiniPlayer 与主视图、列表之间的层次区分。
- [Apple Developer: Materials HIG](https://developer.apple.com/design/human-interface-guidelines/materials) 与 [WWDC 2025: Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) — 参考玻璃材质、高对比边界、减弱透明度退化与适应背景亮度的前景处理。

不改变 ListenFree 既有布局与控件顺序：
`封面 / 标题 / 歌手`、`上一首 / 播放 / 下一首`、`收藏 / 模式 / 队列 / 音量 / 收起`。

## 合成背景假设与对比度口径

1. **输入定义**：`resolve_palette(ThemeMode, float background_luminance) noexcept` 接收**归一化线性 RGB 相对亮度** `background_luminance ∈ [0.0, 1.0]`（IEC 61966-2-1 / WCAG 2.1 权重 `0.2126 R + 0.7152 G + 0.0722 B`）。
2. **禁止降低文字不透明度伪造达标**：所有文本角色 `primary`、`secondary`、`selected`、`disabled` 均输出不透明 8-bit `Srgb`。对比度不足时，显式返回 `scrim.required = true`、底衬色 `scrim.color`、建议覆盖度 `scrim.alpha` 与触发原因 `scrim.reason`。
3. **双合成路径最坏情况包络**：
   - `src/renderer.cpp` 当前使用 `DXGI_FORMAT_B8G8R8A8_UNORM`（非 `_SRGB` 视图）进行 Direct2D / D3D11 合成，即**伽马编码 sRGB 空间 alpha 混合**。
   - 在高饱和封面（例如纯红 `#FF0000`、纯蓝 `#0000FF`、纯青 `#00FFFF`）上，伽马编码空间叠加半透明底衬后的有效亮度可能明显偏离线性空间混合。
   - 因此 `blend_srgb_worst_case_luminance()` 同时评估**线性光混合**与**sRGB-UNORM 混合在中性灰及线性 RGB 亮度切片全部可行顶点**下的最坏亮度（深色/高对比模式取最亮上界，浅色模式取最暗下界），再按 `0.01` 步长向上取整求解 `scrim.alpha`。
4. **验收阈值**：
   - 活动文本（`primary` / `secondary` / `selected`）：相对 `effective_background_luminance` ≥ **4.5:1**（`high_contrast` 下实测 ≥ 16.11:1，超过 WCAG AAA 7:1）。
   - 关键图标 / 边界描边 / 进度条已播段（`icon_primary` / `icon_active` / `stroke` / `progress_fill`）：相对 `effective_background_luminance` ≥ **3.0:1**。
   - `disabled_text`：保持不透明 RGB 且在浅色（`#6C7585`）和深色（`#8892A6`）中与 `secondary_text` 明确拉开层次（按 WCAG 2.1 对非活动控件豁免 4.5:1 要求；`high_contrast` 下仍达 **9.71:1**）。
5. **异常输入与高对比退化**：
   - 有限越界输入（`< 0.0f` 或 `> 1.0f`）裁剪至 `[0.0f, 1.0f]`，`-0.0f` 归一化为 `+0.0f`，置位 `input_was_sanitized = true`。
   - `NaN`、`+Inf`、`-Inf` 或非法 `ThemeMode` 枚举值视为未知背景亮度，安全回退至 `scrim.required = true`、`scrim.alpha = 1.0f`（不透明底衬）、`reason = BackingReason::invalid_input`、`reduce_transparency_recommended = true`。
   - `ThemeMode::high_contrast` 始终返回不透明纯黑底衬（`alpha = 1.0f`）、`prefers_solid_surface = true`、`reduce_transparency_recommended = true` 与 `1.5 DIP` 实色 `#FFFFFF` 边界描边，避免切换高饱和/纯白/纯黑封面时大面积闪烁。

## 层次与基础色板（与现有 `src/renderer.cpp` 对照）

### 现有 `src/renderer.cpp` 基准（未修改）

| 用途 | 现有常量 | 约合 HEX | 在 `#090B10`（`clear`）对比度 | 在 `L = 0.15` 对比度 | 在 `L = 0.50` 对比度 |
| --- | --- | --- | --- | --- | --- |
| `clear` | `{0.037, 0.043, 0.064}` | `#090B10` | — | — | — |
| `normal` | `{0.94, 0.96, 1.00}` | `#F0F5FF` | 18.00:1 | 4.80:1 | 1.75:1（不足） |
| `muted` | `{0.62, 0.68, 0.78}` | `#9EADC7` | 8.68:1 | 2.31:1（不足） | 1.19:1（不足） |
| `accent` | `{0.99, 0.50, 0.61}` | `#FC809C` | 8.16:1 | 2.18:1（不足） | 1.26:1（不足） |

### 新增 `lf::ui::Palette` 角色色卡

层次顺序（列表正文不叠多层玻璃）：`list_canvas` → `sidebar_tint` → `island_tint` → `popover_tint`。

| 角色 | 浅色 (`light`) | 深色 (`dark`) | 高对比 (`high_contrast`) | 用途说明 |
| --- | --- | --- | --- | --- |
| `list_canvas` | `#F7F8FB` | `#090B10` | `#000000` | 列表主画布（干净无玻璃叠层） |
| `list_row_selected` | `#E9ECF4` | `#1E2230` | `#1F2433` | 列表当前曲目选中行底色 |
| `sidebar_tint` | `#ECEFF6` | `#141822` | `#000000` | 左侧圆角侧栏参考着色 |
| `island_tint` | `#FFFFFF` | `#1B202E` | `#000000` | 底部浮岛参考着色（高于侧栏） |
| `popover_tint` | `#F2F4F9` | `#22283A` | `#0A0D12` | 音量竖向胶囊 / 浮层着色 |
| `scrim.color` | `#F6F8FC` | `#0B0E14` | `#000000` | 对比度不足时推荐的不透明底衬基色 |
| `primary_text` | `#11141B` | `#F5F7FC` | `#FFFFFF` | 曲名 / 主导航 / 标题（活动 ≥ 4.5:1） |
| `secondary_text` | `#3B4252` | `#CBD3E3` | `#E6ECF7` | 歌手 / 专辑 / 未选中项 / 时间（活动 ≥ 4.5:1） |
| `selected_text` | `#A61338` | `#FF9BB3` | `#FFE066` | 选中高亮文本（活动 ≥ 4.5:1） |
| `disabled_text` | `#6C7585` | `#8892A6` | `#A7B1C2` | 禁用态不透明文本 |
| `icon_primary` | `#1A1F29` | `#EBF0FA` | `#FFFFFF` | 主控制图标（≥ 3.0:1） |
| `icon_active` | `#A61338` | `#FF85A3` | `#FFE066` | 激活态图标如已收藏/随机/队列（≥ 3.0:1） |
| `icon_disabled` | `#6C7585` | `#8892A6` | `#A7B1C2` | 禁用图标 |
| `progress_track` | `#CED4E0` | `#3E4659` | `#6E778A` | 进度条轨道 |
| `progress_fill` | `#C81D4E` | `#FC809C` | `#FFE066` | 进度条已播段（沿用玫瑰粉主色系，≥ 3.0:1） |
| `stroke` | `#2D3442` (`1.0 DIP`) | `#BAC6DC` (`1.0 DIP`) | `#FFFFFF` (`1.5 DIP`) | 浮岛/侧栏清晰外描边（≥ 3.0:1） |

## 字体角色（系统字体，不随仓库分发）

与 `src/renderer.cpp` 现有 DirectWrite `font()` 字号/字重保持对应，并区分浮岛标题与副标题，同时为时间戳开启等宽数字提示（`tabular_digits`）：

| 字段 | 字号 (DIP) | 字重 | 行高 (DIP) | 首选系统字体 | CJK 回退提示 | 等宽数字 | 对应 `renderer.cpp` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `title` | `26.0` | `600` (SemiBold) | `32.0` | `Segoe UI` | `Microsoft YaHei UI` | `false` | `heading` (`26`, SemiBold) |
| `island_title` | `14.0` | `600` (SemiBold) | `18.0` | `Segoe UI` | `Microsoft YaHei UI` | `false` | 新增区分 |
| `body` | `14.0` | `400` (Regular) | `20.0` | `Segoe UI` | `Microsoft YaHei UI` | `false` | `body` (`14`, Regular) |
| `secondary` | `12.0` | `400` (Regular) | `16.0` | `Segoe UI` | `Microsoft YaHei UI` | `false` | 新增区分 |
| `control` | `16.0` | `600` (SemiBold) | `20.0` | `Segoe UI` | `Microsoft YaHei UI` | `false` | `center` (`16`, SemiBold) |
| `caption` | `11.0` | `400` (Regular) | `14.0` | `Segoe UI` | `Microsoft YaHei UI` | `true` | `small` (`11`, Regular) |

> 接入提示：Dot 在 Windows DirectWrite 侧继续使用系统字体回退链（`IDWriteFontCollection` / 系统默认回退），组件本身不包含任何字体文件。

## 合成色卡对照（同一组 11 张合成封面）

以下数据由 `lf::ui::resolve_palette`（Linux GCC 13.3.0，`-std=c++23 -O2`）直接输出。`comp` 为 `blend_srgb_unorm(封面, scrim.color, scrim.alpha)` 模拟 `DXGI_FORMAT_B8G8R8A8_UNORM` 混合后的合成色；`txt` / `ico` 为相对于最坏情况有效亮度 `effL` 的最小对比度。**仅几何/色值计算预览，非 Windows 渲染截图。**

### 浅色模式 (`ThemeMode::light`，`scrim.color = #F6F8FC`)

| 合成封面 | RGB | `L` | `scrim.required` | `alpha` | `reason` | `effL` | `comp` | `txt` 最小 | `ico` 最小 | 建议减透明 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `pure_black` | `#000000` | `0.0000` | `true` | `0.81` | `low_contrast_text` | `0.5826` | `#C7C9CC` | `4.56:1` | `3.38:1` | `false` |
| `deep_indigo` | `#1C008C` | `0.0214` | `true` | `0.80` | `low_contrast_text` | `0.5820` | `#CAC6E6` | `4.56:1` | `3.38:1` | `false` |
| `sat_blue` | `#0000FF` | `0.0722` | `true` | `0.79` | `low_contrast_text` | `0.5803` | `#C2C4FD` | `4.55:1` | `3.37:1` | `false` |
| `sat_red` | `#FF0000` | `0.2126` | `true` | `0.74` | `low_contrast_text` | `0.5767` | `#F8B8BA` | `4.52:1` | `3.35:1` | `false` |
| `mid_gray` | `#808080` | `0.2159` | `true` | `0.74` | `low_contrast_text` | `0.5837` | `#D7D9DC` | `4.57:1` | `3.39:1` | `false` |
| `sat_magenta` | `#FF00FF` | `0.2848` | `true` | `0.71` | `low_contrast_text` | `0.5823` | `#F9B0FD` | `4.56:1` | `3.38:1` | `false` |
| `neon_orange` | `#FF7000` | `0.3285` | `true` | `0.59` | `low_contrast_text` | `0.5803` | `#FAC095` | `4.55:1` | `3.37:1` | `false` |
| `sat_green` | `#00FF00` | `0.7152` | `false` | `0.00` | `none` | `0.7152` | `#00FF00` | `5.52:1` | `4.09:1` | `false` |
| `sat_cyan` | `#00FFFF` | `0.7874` | `false` | `0.00` | `none` | `0.7874` | `#00FFFF` | `6.04:1` | `4.48:1` | `false` |
| `sat_yellow` | `#FFFF00` | `0.9278` | `false` | `0.00` | `none` | `0.9278` | `#FFFF00` | `7.06:1` | `5.23:1` | `false` |
| `pure_white` | `#FFFFFF` | `1.0000` | `false` | `0.00` | `none` | `1.0000` | `#FFFFFF` | `7.58:1` | `5.61:1` | `false` |

### 深色模式 (`ThemeMode::dark`，`scrim.color = #0B0E14`)

| 合成封面 | RGB | `L` | `scrim.required` | `alpha` | `reason` | `effL` | `comp` | `txt` 最小 | `ico` 最小 | 建议减透明 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `pure_black` | `#000000` | `0.0000` | `false` | `0.00` | `none` | `0.0000` | `#000000` | `10.59:1` | `8.71:1` | `false` |
| `deep_indigo` | `#1C008C` | `0.0214` | `false` | `0.00` | `none` | `0.0214` | `#1C008C` | `7.42:1` | `6.10:1` | `false` |
| `sat_blue` | `#0000FF` | `0.0722` | `true` | `0.07` | `low_contrast_text` | `0.0675` | `#0101EF` | `4.51:1` | `3.71:1` | `false` |
| `sat_red` | `#FF0000` | `0.2126` | `true` | `0.70` | `low_contrast_text` | `0.0668` | `#540A0E` | `4.53:1` | `3.73:1` | `false` |
| `mid_gray` | `#808080` | `0.2159` | `true` | `0.71` | `low_contrast_text` | `0.0657` | `#2D2F33` | `4.58:1` | `3.76:1` | `false` |
| `sat_magenta` | `#FF00FF` | `0.2848` | `true` | `0.78` | `low_contrast_text` | `0.0661` | `#410B48` | `4.56:1` | `3.75:1` | `false` |
| `neon_orange` | `#FF7000` | `0.3285` | `true` | `0.81` | `low_contrast_text` | `0.0659` | `#392110` | `4.57:1` | `3.75:1` | `false` |
| `sat_green` | `#00FF00` | `0.7152` | `true` | `0.92` | `low_contrast_text` | `0.0612` | `#0A2112` | `4.76:1` | `3.91:1` | `true` |
| `sat_cyan` | `#00FFFF` | `0.7874` | `true` | `0.92` | `low_contrast_text` | `0.0670` | `#0A2127` | `4.53:1` | `3.72:1` | `true` |
| `sat_yellow` | `#FFFF00` | `0.9278` | `true` | `0.94` | `low_contrast_text` | `0.0598` | `#1A1C13` | `4.82:1` | `3.97:1` | `true` |
| `pure_white` | `#FFFFFF` | `1.0000` | `true` | `0.94` | `low_contrast_text` | `0.0641` | `#1A1C22` | `4.64:1` | `3.82:1` | `true` |

### 高对比模式 (`ThemeMode::high_contrast`，`scrim.color = #000000`)

以上全部 11 张合成封面均返回：`scrim.required = true`、`alpha = 1.00`、`reason = high_contrast_mode`、`effL = 0.0000`、`comp = #000000`、`txt 最小 = 16.11:1`（`primary = 21.00:1`、`secondary = 17.71:1`、`selected = 16.11:1`）、`ico 最小 = 16.11:1`、`stroke.width_dip = 1.5`、`reduce_transparency_recommended = true`。

## 层次关系示意图（仅几何/分层说明）

```mermaid
flowchart LR
  Canvas["list_canvas (干净列表画布)"] --> RowSel["list_row_selected (当前行)"]
  Canvas --> Sidebar["sidebar_tint + stroke (侧栏玻璃)"]
  Sidebar --> Island["island_tint + scrim + stroke (浮岛)"]
  Island --> Popover["popover_tint + stroke (音量/队列浮层)"]
```

## 与 `shaders/glass.hlsl` 后续接入说明

当前 `shaders/glass.hlsl` 将玻璃区域固定向深色 `{0.065, 0.077, 0.105}` 混合；若 Dot 后续接入 `lf::ui::resolve_palette`：
- 传入局部采样背景（或封面缩略图降采样）的归一化线性 RGB 相对亮度，注意区别已混色玻璃表面亮度与原封面亮度，避免重复叠加 `scrim`。
- 当 `scrim.required == true` 时，可在玻璃着色器或 Direct2D 文本下层绘制 `scrim.color` + `scrim.alpha`；若 `reduce_transparency_recommended == true`，可进一步收敛折射强度。
- `stroke` 可与边缘高光叠加，确保深底深玻璃或亮底浅玻璃时仍保留 ≥ 3:1 的几何边界。

## 验收与待验证边界

- **已在云端 Linux 验证**：纯 C++23 头文件零警告编译（`-std=c++23 -O2 -Wall -Wextra -Werror` 及 `-Wpedantic` / `-Wconversion -Wsign-conversion`）、端点/饱和封面/201 步全亮度扫描/单调性/NaN/Inf/越界/非法枚举/高对比测试、仓库现有 8 项 portable CTest。
- **待 Dot 在 Windows x64 验收**：MSVC / MinGW-w64 编译链接、DirectWrite 实际渲染与中英混排字形回退、`100% / 125% / 150%` DPI 清晰度、窄窗与最大化裁切、`shaders/glass.hlsl` 实机叠层观感、系统高对比主题切换与 `2560×1600 / 165 Hz` 实机表现。
