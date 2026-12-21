# spikes/gpui-glass · Issue #8 隔离验证原型

本目录是面向 Issue #8 的**独立、可随时删除**的小型验证程序（显式声明空 `[workspace]`，不接入产品 workspace，不修改全局 `Cargo.toml`/`Cargo.lock`、C++、CI 或音频）。

- 目标分支：`dot/rust-gpui`
- 验证场景：ListenFree 底部浮岛（严格保持 `docs/product.md` 顺序：`封面/曲名与歌手专辑` → `上一首/播放暂停/下一首` → `收藏/模式/队列/音量/收起`，加进度条与两侧时间）。
- 完整分析报告：[`docs/ui/gpui-glass-port.md`](../../docs/ui/gpui-glass-port.md)

## 为什么是零外部依赖 CPU 参考核验原型（可复现阻塞）

当前 Linux 开发沙盒环境（`Linux devbox 6.18.65 x86_64`，`rustc 1.100.0` / `cargo 1.100.0`）存在以下已核实阻塞，无法直接编译或渲染 `gpui-ce` / `gpui-fusion`：

1. **无法解析 crates.io**：`curl -v --max-time 5 https://crates.io/api/v1/crates/serde` 返回 `curl: (6) Could not resolve host: crates.io`，因此 `cargo` 无法拉取 `wgpu`、`naga`、`gpui` 的 crates.io 传递依赖。
2. **无 Windows 目标工具链与运行时**：`rustup target list --installed` 仅含 `x86_64-unknown-linux-gnu`（无 `x86_64-pc-windows-msvc`），无 D3D11/DX12、`D3DCompile` 或 DirectComposition 环境。
3. **无 GPU Vulkan ICD**：`/usr/share/vulkan/icd.d` 不存在（仅存在 loader `/usr/lib/x86_64-linux-gnu/libvulkan.so.1.3.275`），无法进行 GPU 离屏渲染。

因此本原型以零依赖、无 `unsafe` 的 Rust 2024 二进制核验可离线验证的核心契约，**不是 GPU/GPUI 渲染截图，也不是 Windows 实机性能测试**。

## 验证范围（已测 vs 未测）

- **已测（Linux CPU 软件参考核验）**：
  - ListenFree 浮岛 10 个控件与进度条在 `2560×1600 @ 100%/125%/150%` 及窄窗 `960×640` 下的左→右顺序、非重叠与视口边界。
  - 连续圆角（归一化 Lp 超椭圆 `n=4.0`，`[2.0, 7.0]` 钳制）对比圆形 L2 圆角在直边-圆角接缝处的曲率平滑性，以及 `backdrop.wgsl` 圆形外裁剪差值（`> 1 px`）。
  - 局部采样矩形与半分辨率模糊 scissor 边界（`dilation_px`/`padding` 参考 `gpui-fusion` `d6c84124` 的 `paint_glass_shader` 与 `wgpu_renderer.rs::draw_backdrop_blurs`；半分辨率裁剪已修正为分别映射 `floor(left/2)` 与 `ceil(right/2)` 后相减，修复 `d6c84124` 旧公式在奇数起止组合漏 1 列/行的缺陷，并覆盖奇数起点/终点及奇偶视口边缘）。
  - 前景无重影与暗色文本对比度：在纯白/纯黑/彩色条纹/高频棋盘格合成背景上，验证“先快照背景 → 半分辨率可分离高斯模糊与折射 → 再画全分辨率前景”产生 **0 px** 前景溢出重影，且负对照（错误绘制顺序）会被检测到；叠加 `dark_text_background_limit` 钳制后文本/图标满足 `≥ 4.5:1` / `≥ 3.0:1`。
  - `2560×1600 BGRA8` 纹理字节数解析计算（明确标记为解析估算，非 GPU 显存实测）。
- **未测**：
  - `gpui-ce`（D3D11/WGPU）与 `gpui-fusion`（WGPU DX12 / D3D11 `naga`→HLSL SM5.0）在 Windows x64 上的真实编译、首帧着色器编译抖动与离屏渲染截图。
  - 165 Hz 高刷掉帧率、GPU 每帧耗时、真实 VRAM/私有工作集、整机能耗与停绘提交帧数。
  - DirectWrite/系统字体塑形、亚像素抗锯齿及动态缩放拖拽过程。

## 可复跑命令

在仓库根目录执行：

```bash
cd spikes/gpui-glass
cargo test --offline --locked
cargo run --offline --locked
```

> 说明：由于仓库根 `.gitignore` 仅忽略 `/target/`（未忽略 `**/target/`），若本地运行产生 `spikes/gpui-glass/target/`，提交前请删除该目录（例如 `rm -rf target`）。

## 许可与归属

本原型无任何第三方图片、Apple 资产、歌词、字体或私人音频。以下按**实质移植**、**仅参考的算法/数据**与**原创合成夹具**分开标注：

### 1. 实质移植片段（Direct Ports）

| 符号（`src/main.rs`） | 上游来源与精确 SHA | 许可与版权归属 |
|---|---|---|
| `superellipse_rounded_rect_sdf` | 逐项对应移植自 `cradiy/gpui-fusion` @ `343388927459765a6b91b33f4e01b792150aaf18`：`crates/gpui_effects/src/surface/shaders/liquid_glass_shape.wgsl`（`glass_superellipse_distance`，第 43–57 行） | Liquid Glass Studio **MIT**（`Portions copyright (c) 2024 Charles Yin`，`LICENSE-liquid-glass-studio`）+ `gpui_effects` **MIT**（`Copyright (c) 2026 cradiy`，`LICENSE-MIT`） |
| `circular_rounded_rect_sdf` | 逐项对应移植自 `cradiy/gpui-fusion` @ `d6c84124af8775db003b17c6393c3e38e1097ac5` / `343388927459765a6b91b33f4e01b792150aaf18`：`crates/gpui_effects/src/surface/shaders/liquid_glass_shape.wgsl`（`glass_distance`，第 1–11 行） | `gpui_effects` **MIT**（`Copyright (c) 2026 cradiy`，`LICENSE-MIT`） |
| `dark_text_background_limit` | 移植自本仓库冻结基线 `src/ui/theme/glass_text.hpp` | 本仓库内部代码 |

### 2. 仅参考的算法与数据（未逐项移植源码）

- `plan_local_capture`：`dilation_px` 与 `padding = blur_radius.abs() * 2.0 + 2.0` 公式参考 `cradiy/gpui-fusion` @ `d6c84124` 的 `paint_glass_shader` 与 `crates/gpui_wgpu/src/wgpu_renderer.rs`（`draw_backdrop_blurs`，Apache-2.0）。半分辨率裁剪已由本原型改为独立映射起止端点（`floor(left/2)` 与 `ceil(right/2)` 相减）；该端点映射方向亦见 `34338892` 的 `wgpu_renderer.rs:4843-4858`（使用 `blur_scale_x/y`）。
- `separable_half_res_blur`：仅参考 `backdrop_blur.wgsl` 的双线性配对可分离高斯采样思路，以纯 CPU 标量代码独立重写。
- `analytical_backdrop_vram_bgra8`：基于源码审计得到的纹理尺寸与数量公式作解析估算，非 GPU 实测。
- 浮岛布局顺序与示例配色：依据本仓库 `docs/product.md` 与 `src/ui/theme/palette.hpp`；`srgb_to_linear` / `linear_to_srgb` / `relative_luminance_u8` / `contrast_ratio` 为 IEC 61966-2-1 与 WCAG 2.x 标准数学定义。

### 3. 原创合成测试夹具

- `IslandLayout`、`corner_curvature_at_fraction`、`Framebuffer`、`build_synthetic_backdrop`、`paint_synthetic_foreground`、`composite_glass_island`（不含上述已归属 SDF 函数）、`run_ghosting_and_contrast_check`、`main` 与 `tests`。

### 适用上游许可全文

#### Liquid Glass Studio — `LICENSE-liquid-glass-studio`

取自 `cradiy/gpui-fusion` @ `343388927459765a6b91b33f4e01b792150aaf18`（`crates/gpui_effects/src/surface/shaders/LICENSE-liquid-glass-studio`）：

```text
MIT License

Copyright (c) 2024 Charles Yin

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

#### `cradiy/gpui-fusion`（`gpui_effects`）— `LICENSE-MIT`

取自 `cradiy/gpui-fusion` @ `343388927459765a6b91b33f4e01b792150aaf18`（`LICENSE-MIT`）：

```text
MIT License

Copyright (c) 2026 cradiy

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

完整项目级许可证清单见 [`docs/ui/gpui-glass-port.md`](../../docs/ui/gpui-glass-port.md)。
