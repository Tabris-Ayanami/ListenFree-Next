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
  - 局部采样矩形与半分辨率模糊 scissor 边界（对照 `gpui-fusion` `d6c84124` 的 `paint_glass_shader` 外扩与 `wgpu_renderer.rs::draw_backdrop_blurs` padding 公式）。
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

- 本原型代码均为原创合成几何与测试夹具，无任何第三方素材、Apple 资产、歌词、字体或私人音频。
- 超椭圆圆角距离公式为标准归一化 Lp 圆角盒数学形式，与 `gpui-fusion` @ `343388927459765a6b91b33f4e01b792150aaf18` 中的 `glass_superellipse_distance`（衍生自 Liquid Glass Studio，`Copyright (c) 2024 Charles Yin`，MIT 许可）一致；`dark_text_background_limit` 公式来自本仓库 `src/ui/theme/glass_text.hpp`。完整许可证清单见 [`docs/ui/gpui-glass-port.md`](../../docs/ui/gpui-glass-port.md)。
