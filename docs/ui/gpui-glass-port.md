# Rust / GPUI 玻璃可移植性验证报告（Issue #8）

> 状态：静态源码审计 + 隔离 CPU 契约核验原型已完成；**GPU 渲染截图、Windows x64 编译、165 Hz 帧时间、实测显存与功耗均未测**。
> 目标分支：`dot/rust-gpui` @ `1509f218f8b2b0d0d1cba567d52aa0d30df9bea3`
> 视觉基准：严格以 ListenFree 浮岛分组、顺序与层级为准（[`docs/product.md`](../product.md)），Apple Music 仅作材质与运动参考，`gpui-apple-music-demo` 与 `gpui-fusion` 仅作 GPUI 工程技术参考，不照搬布局或素材，**未将 `gpui-fusion` 添加为产品依赖**。

---

## 1. 锁定对照源码 SHA 清单

所有结论均来自以下精确提交的源码核验（通过 GitHub API 读取，未依赖上游 README 宣称）：

| 仓库 / 组件 | 锁定 SHA | 角色与核验来源 |
|---|---|---|
| `li-ming1/meliora` | `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（`v0.0.9`） | 候选底座基线；`Cargo.toml` / `Cargo.lock` |
| `gpui-ce/gpui-ce` | `ae7c41157feb180ce096cd1afdb2d6b48850b539` | Meliora `Cargo.lock` 锁定的 `gpui 0.2.2` / `gpui_windows 0.1.0` / `gpui_wgpu 0.1.0` |
| `hummingbird/gpui-unofficial-shim`（vendored） | `74c47fc`（注释记载） | Meliora `vendor/gpui-unofficial-shim/Cargo.toml`，将 `gpui-ce` 包装为 `gpui-unofficial 0.231.2` |
| `cradiy/gpui-apple-music-demo` | `2f725099259115becf93afaed816239737f0f045` | 调用方式技术参考；`Cargo.toml` / `Cargo.lock` |
| `cradiy/gpui-fusion`（Demo 锁定） | `d6c84124af8775db003b17c6393c3e38e1097ac5` | Demo `Cargo.lock` 实际锁定的 `gpui` / `gpui_effects` / `gpui_render` / `gpui_windows` / `gpui_wgpu` |
| `cradiy/gpui-fusion`（评估文档引用） | `343388927459765a6b91b33f4e01b792150aaf18` | 比 `d6c84124` **领先 41 commits**，含 `224edaa5e005`（破坏性统一玻璃材质 API）、`a7da7610b1f0`（复用嵌套捕获）、`b5b0e74b9738`（空闲内存回收）、`343388927459`（透明背景保留）；另于 `wgpu_renderer.rs:4843-4858` 改为按起止端点分别映射半分辨率 scissor |
| `cradiy/scap`（`gpui-scap 0.0.9-gpui`） | `c94020e8542415fe676e4cfb804f4b5edcb1fe3d` | 可选 `screen-capture` 特性依赖；**窗口内玻璃折射不依赖它** |

> [!WARNING]
> `docs/rust-gpui-evaluation.md` 中同时出现 Demo 所锁 `d6c84124` 与后续 `34338892`。两者之间 `224edaa5e005 feat(effects)!: unify glass materials and adapt UIC controls` 已变更玻璃材质 API（例如引入 `LiquidGlassStyle`）并在 `liquid_glass_shape.wgsl` 新增超椭圆距离函数与 `LICENSE-liquid-glass-studio` 归属。后续若参考或移植，必须二选一固定精确 SHA。

---

## 2. 两套 GPUI fork 类型与依赖兼容性结论

**结论：不可假设类型兼容，不可直接将 `gpui-fusion` 的 `gpui_effects` 引入 Meliora / `gpui-ce`。**

| 维度 | `gpui-ce`（`ae7c4115`） | `gpui-fusion`（`d6c84124`） |
|---|---|---|
| `gpui` crate 名/版本 | `gpui 0.2.2`（`gpui-ce` fork） | `gpui 0.2.2`（`gpui-fusion` fork，同名不同源） |
| `wgpu` 版本 | `29.0.3`（根 `Cargo.toml:168`） | `30.0.1`（根 `Cargo.toml:271`） |
| `naga`（运行时着色器翻译） | `gpui_windows` 无 `naga` 依赖 | `30.0.0`，`wgsl-in`/`msl-out`/`hlsl-out`（根 `Cargo.toml:91`） |
| `Scene` 背景原语 | `backdrop_filters: Vec<BackdropFilter>`（`scene.rs:54,751-765`） | `backdrop_blurs: Vec<BackdropBlur>`（`wgpu_renderer.rs:1845`、`directx_renderer.rs:400`） |
| 效果能力 | 仅 `ScaledFilter::Blur(radius)` 单一高斯模糊变体（`directx_renderer.rs:32-36`） | 任意 WGSL `BackdropShader`（折射、色散、边缘染色、高光、合并 SDF、`EffectUniforms` 8 个 `vec4` 槽位） |
| 关键前置 API | 无 `Window::paint_backdrop_effect` / `BackdropShader` | `Window::paint_backdrop_effect`、`Window::raster_scale_factor`、`Div::on_paint_before_children` |
| `gpui_effects` 耦合 | — | 强依赖 `gpui.workspace`、`refineable.workspace`、`scheduler.workspace`、`uic_macros.workspace`（`gpui_effects/Cargo.toml:11-18`） |
| 混用后果 | 同一构建图同时存在两套 `gpui` 会触发类型不匹配（E0308，参见 Meliora `Cargo.toml:164-167` 注释）及 `wgpu 29`/`30` 双版本冲突 | 同左 |

---

## 3. 最小调用链（以 ListenFree 浮岛为验证场景）

ListenFree 浮岛严格保留 [`docs/product.md`](../product.md) 的三组左→右顺序：
`[封面, 曲名/歌手·专辑]` → `[上一首, 播放/暂停, 下一首]` → `[收藏, 播放模式, 队列, 音量, 收起]`，外加进度条与两侧时间。

### 3.1 `gpui-apple-music-demo`（`2f725099`）→ `gpui-fusion`（`d6c84124`）最小调用链

1. 组件挂载（技术参考，不采用其布局）：
   - `player_bar.rs:95-115` → `theme::frosted().appearance(...)`（`FrostedGlass` / `FrostedGlassAppearance`）
   - `now_playing.rs:510-513` → `div().on_paint_before_children(|bounds, style, window, _| paint_liquid_glass(bounds, corners, appearance, window))`
2. `gpui_effects` 封装层：
   - `LiquidGlass::render`（`surface/liquid_glass.rs:269-290`）→ `on_paint_before_children` → `paint_liquid_glass`（`298-311`）→ `paint_deformed_liquid_glass`（`316-345`）→ `paint_glass_shader`（`347-393`）
   - `FrostedGlass::render`（`surface/glass.rs:176-237`）→ `on_paint_before_children` → `PaintBackdropEffect::new(bounds, blur_radius, shader).uniforms(uniforms).corner_radii(Corners::default())`
   - `paint_glass_shader` 将 `bounds` 外扩 `padding = bulge.abs() + ripple.abs() + sampling_reach + 1.0 / scale`，并写入 `LIGHT_SLOT` / `SHAPE_SLOT` / `DEFORMATION_SLOT`，**传入默认 `Corners::default()`**（不让宿主圆形裁剪吃掉自定义 SDF 轮廓）。
3. `gpui` 场景层（`crates/gpui/src/backdrop.rs`、`backdrop.wgsl`）：
   - `window.paint_backdrop_effect(...)` 插入 `BackdropBlur` 原语到 `Scene::backdrop_blurs`。
   - `compose_backdrop_shader_wgsl_with_sampling` 将用户 `fn backdrop_effect(input, params) -> vec4<f32>` 与 `Hardware`（WGPU/Metal 采样器）或 `Manual`（D3D11 手动双线性 `textureLoad`）模板拼接。
4. 渲染后端层：
   - WGPU：`WgpuRenderer::draw_backdrop_blurs`（`wgpu_renderer.rs:4709-4920`）→ 裁剪拷贝 `frame_texture → backdrop_source` → 半分辨率水平模糊（scissor）→ 半分辨率垂直模糊（scissor）→ 全分辨率合成（同时绑定 raw `source_view` 与 blurred `result_view`）。
   - D3D11：`DirectXRenderer::draw_backdrop_blurs`（`directx_renderer.rs:743-903`）→ `CopyResource` → 半分辨率水平模糊 → 半分辨率垂直模糊 → 全分辨率合成。
5. 前景子元素绘制：因触发点在 `on_paint_before_children`，浮岛封面、文字与五个尾部矢量图标在玻璃合成**之后**以全分辨率绘制，不进入 `backdrop_source`。

### 3.2 `gpui-ce`（`ae7c4115`）现状调用链

- 仅存在 `Scene::backdrop_filters: Vec<BackdropFilter>`（`ScaledFilter::Blur`）。
- Windows 默认通过 `DirectXRenderer` 执行（`gpui_platform/Cargo.toml` 中 `wgpu` 特性默认关闭；`gpui_windows/src/window.rs:68-71,148-162`）。
- 无法在不改 `gpui-ce` 渲染器的前提下挂载自定义 WGSL 折射/高光/色散/边缘染色着色器。

---

## 4. Windows 背景捕获 / 模糊 / 合成后端剖析

| 项目 | `gpui-ce`（Meliora 默认） | `gpui-fusion` 主路（WGPU） | `gpui-fusion` 回退（D3D11） |
|---|---|---|---|
| 启用条件 | `gpui_windows` 默认无 `wgpu` 特性 | `!disable_direct_composition` 且 WGPU 初始化成功（`gpui_windows/src/renderer.rs:42-69`） | `disable_direct_composition` 或 WGPU 初始化失败（`renderer.rs:71-75`） |
| 图形 API | Direct3D 11 + DirectComposition | `wgpu::Backends::DX12`（`wgpu_renderer.rs:5724-5725`、`wgpu_context.rs:84-85`） | Direct3D 11 + DirectComposition |
| 捕获范围 | 仅窗口内已绘制场景（`scene_color` 离屏 RT） | 仅窗口内已绘制帧（`copy_texture_to_texture` 裁剪拷贝，`wgpu_renderer.rs:4783-4797`） | 仅窗口内已绘制帧（**`CopyResource` 全帧拷贝**，`directx_renderer.rs:808`） |
| 模糊分辨率与上限 | 半分辨率可分离高斯（最多 32 taps + `tap_step` 扩展，`directx_renderer.rs:1032-1041`） | 半分辨率可分离双线性配对高斯，`blur_radius.0.min(128.0)`（`wgpu_renderer.rs:4802,4841`） | 半分辨率可分离高斯，`blur_radius.0.min(64.0)`（`directx_renderer.rs:822,854`）——与 WGPU **存在半径上限差异** |
| 着色器路径 | 预编译/内置 HLSL 高斯模糊，无自定义效果 | 原生 WGSL，`BackdropSampling::Hardware` | 运行时 `naga` `to_hlsl`（`SM 5.0`，`BackdropSampling::Manual`）+ `D3DCompile`（`directx_renderer.rs:2163-2214`）——**首次绘制存在编译卡顿风险**，需预热 |
| 子树捕获 | `FilterBoundary`（`MAX_FILTER_DEPTH = 2`） | `SubtreeLayer` 支持（`ui_capture.rs`） | **禁用**（`directx_renderer.rs:414` `unreachable!`） |
| 桌面屏幕捕获 | 不使用（`screen-capture` 可选特性） | 不使用（`gpui-scap` 仅在可选 `screen-capture` 特性下启用，`gpui_windows/Cargo.toml:17,45-47`） | 同左；遵循 [`docs/product.md`](../product.md) **严禁启用桌面捕获做应用内折射** |

> [!NOTE]
> 在 `2560×1600` 下，底部高 `151 px` 的浮岛（含 `padding=22×2+2=46 px` 与 `dilation=13 px`）裁剪拷贝仅占屏高约 `9.4%`（`2560×151`）；而 D3D11 回退的 `CopyResource` 每个玻璃实例都会拷贝整张 `2560×1600`（`15.625 MiB`），若同时存在侧栏 + 浮岛 + 音量胶囊将放大 3 倍带宽压力。
>
> **上游已知裁剪缺陷（未做 GPU 实机验证）**：固定的 `gpui-fusion` `d6c84124`（`wgpu_renderer.rs:4770-4781`）把起点 `floor(left * 0.5)` 向下取整，却用 `ceil((right - left) * 0.5)` 计算宽高；在奇数起点 + 奇数终点组合（例如全分辨率半开区间 `[3, 13)`）下会得出 `[1, 6)`，少覆盖 1 列/行（应为 `[1, 7)`）。本仓库 `spikes/gpui-glass` 参考算法已修正为分别映射 `floor(left * 0.5)` 与 `ceil(right * 0.5)` 后相减；上游 `34338892`（`wgpu_renderer.rs:4843-4858`）也已改用分别映射起止端点（乘 `blur_scale_x/y = blur_size / viewport_size`）的写法。

---

## 5. GPU 资源生命周期、显存估算与每帧分配边界

### 5.1 生命周期对比

| 资源 | `gpui-ce` D3D11（`ae7c4115`） | `gpui-fusion` WGPU（`d6c84124`） | `gpui-fusion` D3D11（`d6c84124`） |
|---|---|---|---|
| 分配时机 | **`DirectXResources::new` / `resize` 无条件创建**（`directx_renderer.rs:1248,1285`），即使零模糊场景也占用 VRAM | 惰性分配（仅 `needs_backdrop` 时创建，`wgpu_renderer.rs:1839-1943`） | 惰性分配（`ensure_backdrop_resources`，`directx_renderer.rs:688-704`） |
| 纹理集合 | `scene_color`（全）+ `ping`/`pong`（半）+ `groups × 2`（全） | `backdrop_source`（全，`COPY_DST`）+ `horizontal`/`result`（半，`RENDER_ATTACHMENT`） | 同 WGPU（全 + 半 + 半） |
| 释放策略 | 随 `BlurResources` 在 `resize`/销毁时重建 | `resize` 时调用 `texture.destroy()`（`1818-1826`）；连续 `unused_backdrop_frames >= 120` 帧未用自动释放（`1865-1874`） | `recreate_resources` 置 `None`（`1516-1518`）；无空闲帧释放 |
| 管线缓存 | 固定内置管线 | `EffectPipelineCache`（`pipeline_cache/effects.rs:9` 保留上限 `RETAINED_EFFECT_CAPACITY = 32`）+ `WgpuResources::backdrop_effect_pipelines` | `backdrop_effect_pipelines: HashMap<u64, BackdropPipeline>` + 失败缓存，无容量淘汰 |
| 显存统计 | 无内置统计接口 | `WgpuRenderer::memory_stats()`（`wgpu_renderer/memory.rs:9-23`）报告 `backdrop_texture_bytes` 等 | 无内置统计接口 |

### 5.2 `2560×1600 BGRA8`（4 B/px）解析估算（**未实测 GPU VRAM**）

- 全分辨率单张：`2560 × 1600 × 4 = 16,384,000 B`（`15.625 MiB`）
- 半分辨率单张：`1280 × 800 × 4 = 4,096,000 B`（`3.90625 MiB`）
- `gpui-ce` D3D11 `BlurResources`（3 全 + 2 半，创建即占）：**`57,344,000 B`（`54.69 MiB`）**
- `gpui-fusion` backdrop 目标（1 全 + 2 半，按需创建）：**`24,576,000 B`（`23.44 MiB`）**

> [!IMPORTANT]
> 上述字节数仅为纹理载荷的**解析公式计算**（已由 `spikes/gpui-glass` 断言），不包含交换链、驱动对齐、管线对象、字形图集、在途帧与路径 MSAA 纹理，**不得等同于进程私有工作集或任务管理器 GPU 内存**。

### 5.3 每帧分配与提交边界（源码核查）

1. **`gpui-fusion` WGPU**：
   - `draw_instances_with_texture` / `draw_instances_with_two_textures`（`wgpu_renderer.rs:5210-5280`）**每次绘制都调用 `device.create_bind_group(...)`**——单个 `BackdropBlur` 每帧创建 **3 个 `BindGroup`**（H 模糊、V 模糊、合成），且每次中断主 RenderPass 开启 3 个独立 RenderPass。
   - 每次调用 `queue.write_buffer(&resources.instance_buffer, offset, data)` 写入共享实例缓冲（无新 buffer 分配）；空闲缩容阈值 `capacity <= instance_buffer_capacity / 2`，下限 `2 MiB`（`wgpu_renderer.rs:5477`）。
   - 多玻璃控件（侧栏 + 浮岛 + 音量胶囊）叠加时：源码 `d6c84124` 对每个 `BackdropBlur` 循环独立执行 copy + H + V + composite（**未共享同深度背景采样层**），与 [`docs/architecture.md`](../architecture.md)“同深度玻璃共享背景采样与降采样层”的要求存在优化差距。
2. **`gpui-fusion` D3D11**：
   - `BackdropPipeline::update_buffer`（`directx_renderer.rs:2092-2106`）按 `next_power_of_two` 扩容后复用，稳定态无每帧 GPU buffer 创建。
   - 但 `ensure_backdrop_effect_pipelines`（`706-711`）每帧 `collect::<Vec<_>>()`（含 `BackdropShader` `Arc` clone），且每个 `BackdropBlur` 均执行全帧 `CopyResource`。
3. **`gpui-ce` D3D11**：
   - `dx_blur_pass`（`directx_renderer.rs:985-1012`）复用 `blur_params_buffer`（`update_buffer`），每帧无新 buffer 分配；仅克隆少量 COM 视图引用（`AddRef`）。
   - `draw_backdrop_filter`（`518-529`）未裁剪模糊 pass 区域（在半分辨率全视口运行 H/V 模糊），大屏多控件开销需实机测量。

---

## 6. 连续圆角、局部采样与前景无重影核验

### 6.1 连续圆角现状与外裁剪陷阱

- `gpui-fusion` **`d6c84124`**：`liquid_glass_shape.wgsl` 只有圆形 L2 `glass_distance` 与椭圆变形，**不含超椭圆连续圆角**。
- `gpui-fusion` **`34338892`**：新增 `glass_superellipse_distance`（归一化 `extent * (vx^n + vy^n)^(1/n)`，`n` 钳制于 `2.0..=7.0`，避免大尺寸浮点溢出；源自 Liquid Glass Studio MIT）。
- **外裁剪陷阱**：`crates/gpui/src/backdrop.wgsl` 的 `fs_backdrop` 会用 `instance.corner_radii` 计算圆形 L2 `backdrop_rounded_rect_distance` 乘入 `alpha`。若调用方把非零圆角传入 `PaintBackdropEffect::corner_radii` 而着色器绘制超椭圆（`n=4`），`spikes/gpui-glass` 测得圆角肩部差值达 **`-2.844 px`**（超椭圆会被圆形宿主裁剪切角）。因此**必须传 `Corners::default()`**，由着色器全权输出轮廓 `coverage`。

### 6.2 隔离原型 `spikes/gpui-glass` CPU 核验结果

运行环境：`Linux devbox 6.18.65 x86_64`、`rustc 1.100.0`、`cargo 1.100.0`（零外部依赖，`#![forbid(unsafe_code)]`，`#![deny(warnings)]`）。

实际命令输出摘要（`cargo test --offline --locked` 与 `cargo test --release --offline --locked`：**8 passed, 0 failed**）：

| 验证项 | 实测 CPU 输出 | 证据等级 |
|---|---|---|
| ListenFree 浮岛顺序（10 控件 + 进度条/时间） | `2560×1600 @ 100%/125%/150%` 与 `960×640 @ 100%` 均通过（无重叠、左→右严格单调、在视口内） | CPU 逻辑已测 |
| 连续圆角接缝曲率（`r=24`, `x=0.01r`） | L2 (`n=2`) = `0.04167`（阶跃）vs 超椭圆 (`n=4`) = `0.00001`（平滑趋零） | CPU 解析/数学已测 |
| 外裁剪差值 | 超椭圆(`n=4`) − 圆形 L2 在 `(106,20)` 差 `-2.844 px` | CPU 数学已测 |
| 局部采样 & 半分辨率 scissor | `2560×1600` 浮岛 `copy=(0,1449 2560×151)`、`half-scissor=(0,724 1280×76)`、`dilation=13.00 px`；奇数起止复现 `[3,13)×[3,13)` → `[1,7)×[1,7)`（`d6c84124` 旧公式给出 `[1,6)`）；4 种起止奇偶性与奇偶视口（`64`/`65`/`1281×721`）边缘全覆盖；离屏返回 `None` | CPU 逻辑已测 |
| 前景无重影（纯白/纯黑/条纹/棋盘格） | 正确时序（先快照后画前景）：halo 误差 **`0`（0 px）**；错误时序负对照：halo 误差 **`55`（3960 px）** | CPU 软件光栅已测 |
| 暗色文本对比度（叠加 `dark_text_background_limit`） | 玻璃内最差文本对比度 **`4.62:1`（≥ 4.5）**、图标 **`6.08:1`（≥ 3.0）** | CPU 软件光栅已测 |
| GPU 渲染 / HLSL 编译 / 165 Hz / VRAM / 功耗 | — | **未测** |

---

## 7. 可复跑命令与阻塞说明

### 7.1 本环境可直接复跑（离线）

```bash
cd spikes/gpui-glass
cargo test --offline --locked
cargo run --offline --locked
```

本环境阻塞（详见 [`spikes/gpui-glass/README.md`](../../spikes/gpui-glass/README.md)）：
- `crates.io` 无法解析 DNS（`curl: (6) Could not resolve host: crates.io`）。
- 无 `x86_64-pc-windows-msvc` 目标、无 D3D11/DX12/DirectComposition 运行时。
- 无 Vulkan ICD（`/usr/share/vulkan/icd.d` 不存在）。

### 7.2 后续 Windows x64 联网环境待测命令（**本轮未执行**）

1. 在固定 `gpui-fusion` SHA（需 Dot 确认选 `d6c84124` 或 `34338892`）的独立目录执行：
   ```powershell
   cargo test --locked -p gpui_effects --lib
   cargo test --locked -p gpui_windows --lib
   ```
   （核验 WGSL→HLSL 翻译与 `D3DCompile` 断言；上游 `directx_renderer.rs:2824` 含 `frosted_glass_backdrop_translates_and_compiles_for_directx`。）
2. 若在有 GPU 机上验证 `WgpuOffscreenRenderer`（`DX12`）：按 `gpui-fusion` 测试名运行 `-- --ignored`，采集真实截图并记录适配器、驱动、DPI、PresentMon 帧时间与 `memory_stats()`。

---

## 8. 许可证与第三方归属清单

| 项目 / 文件 | 许可证 | 关键义务 / 注意事项 |
|---|---|---|
| `li-ming1/meliora`（`d536f5d4`） | Apache-2.0（顶层） | 保留声明；底层 `Symphonia`、`fdk-aac-sys` 等另行核对（见 `docs/rust-gpui-evaluation.md`） |
| `gpui-ce/gpui-ce`（`ae7c4115`） | Apache-2.0（`LICENSE.md`） | 保留版权与修改声明 |
| `gpui-unofficial-shim`（`74c47fc`） | Apache-2.0（上游标注） | 保留作者 `mailliw` 声明 |
| `cradiy/gpui-apple-music-demo`（`2f725099`） | MIT（`Copyright (c) 2026 cradiy`） | 仅作调用参考，不复制页面/SVG/截图 |
| `cradiy/gpui-fusion`（`d6c84124` / `34338892`） | **分包双许可**（`LICENSES.md`）：Zed 衍生包（`gpui`、`gpui_windows`、`gpui_wgpu` 等）为 **Apache-2.0**；`cradiy` 原创包（`gpui_effects`、`gpui_render`、`uic` 等）为 **MIT** | 若移植具体包，须同时保留对应 `LICENSE-APACHE` / `LICENSE` 与 `LICENSES.md` 归属 |
| Liquid Glass Studio（见 `34338892` `crates/gpui_effects/src/surface/shaders/LICENSE-liquid-glass-studio`） | MIT（`Copyright (c) 2024 Charles Yin`） | 若采用超椭圆/LCH 折射着色器源码，须保留 Charles Yin 版权与 MIT 全文；`spikes/gpui-glass` 移植了 `glass_superellipse_distance`，完整 MIT 原文已保留于 [`spikes/gpui-glass/README.md`](../../spikes/gpui-glass/README.md) |
| `cradiy/scap`（`gpui-scap`，`c94020e8`） | 未纳入产品（未详审其全量传递依赖） | 仅在 `screen-capture` 特性下启用，**产品禁止启用桌面捕获做折射** |
| `spikes/gpui-glass`（本轮新增） | 含实质移植片段与原创合成夹具（见 README 分类表） | 移植自 `gpui_effects` 的 `glass_distance` / `glass_superellipse_distance` 均受 MIT 约束，适用许可全文已保留于 [`spikes/gpui-glass/README.md`](../../spikes/gpui-glass/README.md)；独立 `[workspace]`，可整目录删除 |

---

## 9. 证据等级与给 Dot 的决策输入

- **已确认（源码审计 + CPU 契约核验）**：
  1. `gpui-ce` 与 `gpui-fusion` 不可直接混装（两套 `gpui` fork + `wgpu 29` vs `30`）。
  2. 如果最终坚持保留 Meliora 的 `gpui-ce` 底座（当前主方案），获得 ListenFree 所需的折射/高光/连续圆角玻璃有两条现实路径（均需 Dot 决策，本任务不改选型）：
     - **路径 A**：在 `gpui-ce` 的 D3D11/WGPU 上最小化移植 `BackdropBlur` + `BackdropEffect` 原语（裁剪拷贝、独立端点半分辨率 scissor、共享背景层、超椭圆 SDF、去 `create_bind_group` 热路径），同时把 `BlurResources` 改为惰性分配 + 空闲回收。在**未使用模糊且已完成空闲回收**时，可避免 `54.69 MiB`（`57,344,000 B`）纹理载荷估算的常驻占用（**仅解析估算，不是开启玻璃后的实际节省，也不是实测 GPU VRAM**）。
     - **路径 B**：整体切换到固定 SHA 的 `gpui-fusion`（主路 WGPU/DX12），但需单独评估 `gpui-fusion` 上游维护风险、D3D11 回退的 `CopyResource`/运行时 `D3DCompile`/半径上限差异、若停留在 `d6c84124` 时的半分辨率裁剪缺陷、以及将 Meliora UI/core 迁移至 `gpui-fusion` 的成本。
- **仍待 Windows 实机验证（未测）**：DX12 vs D3D11 在 Intel UHD + RTX 4060 Laptop、`2560×1600 @ 165 Hz` 下的真实 GPU 帧时间（目标 p95 < 3 ms）、首帧着色器编译耗时、同深度多玻璃共享采样优化收益与停绘 0 帧提交。
