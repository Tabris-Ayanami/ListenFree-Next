# ListenFree 播放详情经典页预览补丁（Meliora `0003`）

> **状态声明**：本补丁（`vendor-patches/meliora/0003-listenfree-now-playing.patch`）仅改动隔离预览源码的 3 个 UI 白名单路径（含新增同目录纯逻辑模块 `src/ui/immersive/listenfree_layout.rs`），基于 `dot/rust-gpui`（`541283e2da02bbef56441bf63ba9c100fec85a4a`）及已合入的 `0001` + `0002` 重放。本远程 VM 因无法解析 `index.crates.io` 且无 `gpui-ce` 离线缓存，**未完成全应用 `cargo check` / 链接 / 实机运行**；请 Dot 在有依赖访问权限的云端环境补跑完整 `cargo check`、测试与画面核验。**Windows 实机、MSVC 构建、长 CJK 截图、DPI、165Hz 帧时间、内存、功耗与依赖分发许可门仍为未测/未完成**。

## 1. 基线、指纹与白名单边界

- 开发基准分支：`dot/rust-gpui`（`541283e2da02bbef56441bf63ba9c100fec85a4a`）
- 固定上游：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）
- 前置补丁：`scripts/prepare-meliora-preview.sh` 默认顺序重放 `0001` + `0002`（未改动 `0001`、`0002` 或准备脚本）
- 补丁文件：`vendor-patches/meliora/0003-listenfree-now-playing.patch`（3570 行）
  - Git blob：`d6c3f13fa8160e5a9a7bf43017367085d73d6940`
  - SHA-256：`85296fefb8bdf6fbbfb7164ba055f8e07b99a037281bc9178b7069a6f00ef8f5`
- 补丁修改范围（严格限 Issue #12 白名单）：
  - `src/ui/immersive.rs`（默认舞台改为 `ImmersiveStageMode::Classic`；新增 `ClassicProgressView`、`ClassicLyricsView`、`render_classic_stage`、`render_media_info_popover`、`render_stage_header_controls`；实现 `HasLikedState` 并在后台查询专辑名/收藏态；完整保留 `PosterWall` 与 `KineticLyrics`）
  - `src/ui/lyrics.rs`（23 行变更：暴露 `Lyrics::content_text()`；`reset_track_state()` 同步清空 `parsed`/`content`、重置 `list_state` 并自增 `parsed_generation`；异步加载未命中缓存时立即 `cx.notify()` 防串旧曲；`parse_lyrics()` 移除 `lrc::interpolate_missing_words()` 调用，不再伪造缺失的逐字时间）
  - `src/ui/immersive/listenfree_layout.rs`（新增纯逻辑模块，零 `gpui`/`meliora_*` 依赖，含经典双栏几何计算、时间/副标题格式化、播放模式循环、进度与歌词重绘门控、离散字号档位、滚动目标钳位及 8 项单元测试）
- 未修改：`src/ui/app.rs`、`src/ui/controls.rs`、`src/ui/controls/info_section.rs`、`src/ui/lyrics/lrc.rs`、`src/ui/lyrics/krc.rs`、`Cargo.toml`、`Cargo.lock`、`crates/`、`assets/`、`translations/`、CI 工作流、`0001` / `0002` 补丁。
- 保留既有公开接口：`ImmersiveView::new(cx, lyrics: Entity<Lyrics>)`、`Models::immersive`、`set_immersive`、`ImmersiveStageMode::{PosterWall, KineticLyrics}`、`Lyrics::parsed_lines`、`Lyrics::parsed_generation`、`parse_lyrics`、`word_progress`、`lerp_color`。
- 依赖与素材许可：未新增依赖、未复制第三方页面资产；所用图标（`CHEVRON_DOWN`、`DISC`、`EQUALIZER`、`GRID`、`HEART`、`HEART_FILLED`、`LYRICS`、`MICROPHONE`、`MINIMIZE`、`MUSIC`、`NEXT_TRACK`、`PAUSE`、`PLAY`、`PLAYLIST`、`PREV_TRACK`、`REPEAT`、`REPEAT_OFF`、`REPEAT_ONCE`、`SHUFFLE`、`VOLUME`、`VOLUME_OFF`）全部来自 Meliora 已随附的 Tabler Icons（见上游 `assets/icons/LICENSE`）。未新增与 `translations/en.json` 或 `controls.rs` 冲突的 `tr!` 键（35 个带默认文案键校验 0 冲突）。

## 2. 原版 ListenFree 经典双栏比例与实现对照

对照基准：[NowPlayingPage.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/pages/NowPlayingPage.qml)（`09e69cfe03520709aa6b131adbda131516214371`）与 [product.md](product.md)。

| 参数 / 区域 | ListenFree `NowPlayingPage.qml` 公式 | 本补丁实现 | 差异与原因 |
| --- | --- | --- | --- |
| `controlScale` | `clamp(min(w/1066, h/709), 0.75, 1.25)` | 一致 | 超窄窗下走带行另设 `transport_scale` 防御缩放（`>= 720px` 时等于 `control_scale`） |
| `horizontalInset` | `clamp(w * 0.0825, 32, 144)` | 一致 | — |
| `contentWidth` / `contentLeft` | `clamp(w - 2*hInset, 0, 1600)`；`(w - contentWidth)/2` | 一致 | — |
| `columnGap` | `clamp(w * 0.06, 48, 112)` | 一致 | — |
| `leftColumnWidth` | `max(0, (contentWidth - columnGap) * 0.41)` | 一致 | — |
| `topInset` / `bottomInset` | `clamp(h * 0.09, 48, 96)` / `clamp(h * 0.09, 62, 96)` | 一致 | — |
| `controlsHeight` / `coverSize` | `244 * scale`；`floor(min(leftCol - 12, availH - controlsH))` | 一致（副标题最小 `10.5px` 下限触发时 `titleAreaHeight` 微增约 2–3px） | 防止 `0.75` 缩放下中文副标题上下裁切 |
| 左栏封面 | 方形、`cornerRadius: 20`、单击收回 | 一致（`rounded(20)` + `managed_image.thumb_max(512)` + 底部 `MUSIC` 占位 + 单击 `set_immersive(false, cx)`） | 720ms 浮岛封面单击可反向连续展开须由 Dot 后续打通跨组件容器 |
| 标题与操作区 | `y = cover + 20*s`、`width = cover + 12`；左 `标题`（`22*s` Bold）+ `歌手 / 专辑`（`12*s`）；右 `收藏` + `媒体信息/下载` | 一致（左单行省略 + 完整 tooltip；右 `HEART/HEART_FILLED` 真实 DB/在线收藏 + `DISC` 真实媒体信息弹层） | 无在线下载后端，不放假下载按钮；本地曲目弹层支持「前往专辑」「在文件夹中显示」；在线流仅显示「Online stream」不暴露原始签名 URL |
| 进度与时间 | 4px 轨（16×s 热区）+ 左 `mm:ss` / 右 `-mm:ss` | 一致（`ClassicProgressView` 独立实体，播放态 `250ms` 量子刷新，暂停拖动即时更新，≥1h 自动 `h:mm:ss`） | 沿用 `slider()` 悬停时间预览与 `seek_to_fraction` 守卫；无直播后端/波形 |
| 走带行顺序 | **模式(40) → 上首(48) → 播放/暂停(64) → 下首(48) → 音效(40)**，间距 `10*s` | 顺序与直径比例完全一致 | 模式左键循环（列表循环/单曲循环/随机/关闭，尊重 `always_repeat`），右键保留 `StopAfterCurrent`；tooltip 明确注明后端尚无无尽模式，未伪造空按钮；音效派发真实 `OpenEqualizer` |
| 音量行 | 静音图标 + 水平滑杆 + 百分比 | 一致（`volume_toggle_target` 真实静音切换 + `33ms` 节流滑杆 + 整数缓存百分比标签，标签槽宽 `>= 28px` 防 `100%` 截断） | — |
| 右栏歌词 | `x = contentLeft + leftCol + gap * 0.82`，`y = max(42, topInset * 0.55)`，`width = w - x - 54` | 坐标公式完全一致 | 共享 `Lyrics` 实体 + 虚拟化 `gpui::list` + `floating_scrollbar` + 垂直居中锚点 `0.50`；当前默认左对齐，字号/对齐/译文开关与评论翻页留待设置接口接入 |
| 顶部/底部入口 | 右上收回（`CHEVRON_DOWN`）；左下队列（`x=32, y=h-50`）；右下舞台/辅助列（`right=12, bottom=18`） | 位置与图标一致 | 左下队列按钮置 `show_queue=true, show_lyrics=false` 并退出沉浸显示真实队列侧栏；右下保留切换至 Meliora `PosterWall`（`GRID`）和 `KineticLyrics`（`LYRICS`），两非经典舞台右上保留返回 `Classic` 与退出按钮 |
| 背景材质 | 全窗模糊封面/动态流转 + `Overflow` 满溢可选 | 复用 Meliora 既有 `backdrop_sharp_fill`（400ms crossfade + `reduced_motion` 硬切）+ 平衡渐变暗幕 | 兼容纯白/纯黑/高饱和封面可读性；模糊/动态背景、液态玻璃与 `Overflow` 满溢风格留待后续专项 |

### 计算得到的典型视口几何（由 `listenfree_layout.rs` 实跑输出）

| 视口 (逻辑 px) | `scale` / `tscale` | `hInset` | `contentW` | `gap` | `leftCol` | `cover` | `ctrlW` / `transportW` | `titleAreaW` / 文本可用宽 | `title` / `sub` 字号 | 右栏歌词 `(x, y, w, h)` | `narrow` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| `640×480` | `0.750 / 0.750` | `52.8` | `534.4` | `48.0` | `199.4` | `185` | `210.0 / 210.0` | `210.0 / 144.0` | `16.5 / 10.5` | `(291.6, 42.0, 294.4, 438.0)` | 是 |
| `800×600`（最小窗） | `0.750 / 0.750` | `66.0` | `668.0` | `48.0` | `254.2` | `242` | `242.0 / 210.1` | `254.0 / 188.0` | `16.5 / 10.5` | `(359.6, 42.0, 386.4, 558.0)` | 是 |
| `1066×709`（基准） | `1.000 / 1.000` | `87.9` | `890.1` | `64.0` | `338.7` | `326` | `326.0 / 280.0` | `338.0 / 254.0` | `22.0 / 12.0` | `(479.1, 42.0, 532.9, 667.0)` | 否 |
| `1280×720` | `1.016 / 1.016` | `105.6` | `1068.8` | `76.8` | `406.7` | `342` | `342.0 / 284.3` | `354.0 / 268.9` | `22.3 / 12.2` | `(575.3, 42.0, 650.7, 678.0)` | 否 |
| `1920×1080` | `1.250 / 1.250` | `144.0` | `1600.0` | `112.0` | `610.1` | `583` | `583.0 / 350.0` | `595.0 / 493.0` | `27.5 / 15.0` | `(861.9, 52.8, 1004.1, 1027.2)` | 否 |
| `2560×1600`（目标） | `1.250 / 1.250` | `144.0` | `1600.0` | `112.0` | `610.1` | `598` | `598.0 / 350.0` | `610.0 / 508.0` | `27.5 / 15.0` | `(1181.9, 52.8, 1324.1, 1547.2)` | 否 |

## 3. 关键状态、长 CJK 标题与歌词语义核查

| 场景 | 实现行为 |
| --- | --- |
| 无曲（`PlaybackState::Stopped` 或 `current_track == None`） | 不再借用 `queue.position == 0` 队头封面；封面区显示 `MUSIC` 占位；标题显示 `NO_TRACK`（`"Nothing playing"`），副标题显示 `APP_NAME`；收藏与媒体信息置灰禁用；进度 `0.0`、`00:00 / -00:00`（`seek_to_fraction` 拦截空定位）；歌词区显示 `NO_LYRICS` |
| 暂停 / 播放 | 中间按钮切换 `PLAY` / `PAUSE`；播放时 `ClassicProgressView` 最多 4Hz 刷新，暂停时拖动/seek 即时更新 |
| 封面有 / 无 | `managed_image` 底层始终垫 `MUSIC` 占位图标；无图或解码期间不留纯黑死块；停止态清空背景槽 |
| 长 CJK 标题与歌手/专辑（双宽度） | `800×600` 窄窗下文本槽宽 `188.0px`（`16.5px` / `10.5px`）、`1280×720` 下 `268.9px`（`22.3px` / `12.2px`）、`2560×1600` 下 `508.0px`（`27.5px` / `15.0px`）；标题与副标题均设 `min_w(0)` + `overflow_x_hidden` + `text_ellipsis`（对齐 `NowPlayingPage.qml` 单行 `ElideRight`）+ hover 完整 tooltip，不挤压右侧收藏/媒体信息按钮 |
| 逐字 vs 普通 LRC vs 纯文本歌词 | `src/ui/lyrics.rs::parse_lyrics()` 不再调用 `lrc::interpolate_missing_words()`；普通 LRC `words` 为空，仅在行切换时整行强调并滚动；KRC 等真实含字时间标签的行保留 `words` 并在**当前活动行**逐字扫色（退出行切回纯文本平滑淡出，防止亮字残影）；无时间轴纯文本走 `Lyrics::content_text()` 可滚动呈现；无歌词显示 `MICROPHONE` + `NO_LYRICS` |
| 切歌不串旧曲 | `Lyrics::reset_track_state()` 同步清空 `parsed`/`content`、重置 `list_state` 并自增 `parsed_generation`；异步加载未命中缓存时立即 `cx.notify()`。`ClassicLyricsView` 另监听 `current_track` 路径变更并立即清空镜像，无论两个观察者触发先后均不闪烁上一首 |
| 位置 tick 解耦与按需重绘 | `ImmersiveView` 在 `Classic` 模式下遇到 `info.position` / `lyrics` tick 均不调自身 `cx.notify()`；左侧封面/标题/走带/音量不随进度 tick 重建；`ClassicLyricsView` 在纯 LRC 行内、字间停顿与尾音后停火；字号按 4 档离散整数 px（`22/24/26/28`）防图集瓦片泄漏，`SmoothScrollFollow` 吸附整 CSS 像素；`reduced_motion` 立即到位且不排帧；隐藏或切离 `Classic` 立刻释放歌词镜像；`Classic` 下频谱 FFT 分析器保持驻车（席位归零） |
| 快捷键与既有舞台 | 根节点保留 `.key_context("Immersive")` + `focus_handle`，`f` / `Escape` 照常进入/退出；`PosterWall`（海报墙）与 `KineticLyrics`（动感歌词+频谱）完全保留，右上可一键互切与退出 |

## 4. 留待 Dot 后续集成的接口与待实现原版细节

- **跨界面接口需求**：
  1. 浮岛封面单击进入 Now Playing 与 720ms 可反向连续展开/收回动画（需 `app.rs` / `controls.rs` 协作承载共享封面 morph 容器）。
  2. 播放详情内嵌悬浮队列抽屉（目前点击左下队列按钮会置 `show_queue=true` 并退出全屏以打开真实队列侧栏，不伪造空抽屉）。
  3. 后端“无尽模式”状态与长按模式按钮切换契约。
  4. 歌词显示偏好设置项（对齐方式、锚点、字号、译文/音译开关、弹簧滚动、非活动行模糊）。
  5. 评论数据源、下载动作与在线动态封面 / MV / 直播波形接口。
  6. 全屏状态下唤起独立 `OpenEqualizer` 设置窗口时在不同系统/合成器上的置顶层级行为（Linux/Windows 实机待核）。
  7. 视觉上待后续专项：`Overflow` 满溢布局、动态/模糊封面背景风格及液态玻璃着色器。

## 5. 可复核重放与编译命令

```sh
bash scripts/prepare-meliora-preview.sh ../meliora-np-preview
git -C ../meliora-np-preview apply --check -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"
git -C ../meliora-np-preview apply -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"
git -C ../meliora-np-preview diff --check
git -C ../meliora-np-preview apply --reverse --check -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"
```

在有 `crates.io` 与 `gpui-ce` git 依赖访问权限的环境补跑完整检查与测试：

```sh
# Linux
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo check --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo test --locked --no-default-features --bin meliora immersive:: --target x86_64-unknown-linux-gnu

# Windows x64 MSVC
cargo check --locked --no-default-features --bin meliora --target x86_64-pc-windows-msvc
cargo test --locked --no-default-features --bin meliora immersive:: --target x86_64-pc-windows-msvc
```

## 6. 本轮实际验证结果、指纹与已知限制

- **运行环境**：Ubuntu 24.04.5 LTS x86_64（remote devbox），`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，已安装 target：`x86_64-unknown-linux-gnu`。
- **AGY 已通过**：
  1. 新目录 `bash scripts/prepare-meliora-preview.sh`（重放 `0001` + `0002`）后执行 `0003` 的 `git apply --check`、`apply`、`diff --check`、`apply --reverse --check`，全部退出码 `0`；`git status -s` 确认仅含 `0001` 的 4 文件 + `0002` 的 3 文件 + 白名单 3 文件（无越界）。
  2. **重放后的 11 项 SHA-256 指纹**（前 7 项与 `Cargo.lock` 同 `docs/rust-gpui-smoke.md` 完全一致）：
     - `95b6f76e2c542de7d1555442040ba57fa15404e80ea65623957567b92870f774  crates/meliora-core/src/paths.rs`
     - `5250e21dcfa3f1c0e50ea13c79d9c708bbf3641d66d4a7fc853de943a9874f83  crates/meliora-settings/src/scan.rs`
     - `e50cd58a7678092491641a0d0db44a3718e7f9a6c5ecc6712a72fc4a00dbcc5e  src/main.rs`
     - `86b380699eda99fc18af1593ba827e763575abb479e7235e3dfa17de49b11f11  src/tray/windows.rs`
     - `9aa3303476e129371dc636bc87522474800c8f5e6483848ca2a391b89b904883  src/ui/app.rs`
     - `cc39fcb249647ed1fedf99a2e908f5aee45ea5ceba2a0f569c3e94cde1a4da91  src/ui/controls.rs`
     - `f82a070bab56706a0311e3e53b90dc9c869a43bfe5e6c9e99d3bb23a10098ea9  src/ui/controls/info_section.rs`
     - `94317651d22328ca9577b22a46165594776b4f8f45a9e63db985d5e172393bcc  src/ui/immersive.rs`
     - `da56590d23ee00b5b712238c3812f0e167027af12f1810ac92d4f24ec49a6037  src/ui/lyrics.rs`
     - `c870385b6c7db3c722f02c842af66e997955f03333a7c1a2532d0673875cd249  src/ui/immersive/listenfree_layout.rs`
     - `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2  Cargo.lock`
  3. `/opt/rustup/toolchains/*/bin/rustfmt --edition 2024 --check src/ui/immersive.rs src/ui/lyrics.rs src/ui/immersive/listenfree_layout.rs`：通过（`REPLAY_RUSTFMT_OK`）。
  4. 通过驱动文件原样编译重放目录中的 `src/ui/immersive/listenfree_layout.rs`（`rustc --edition=2024 --test -D warnings`）：**8/8 通过**（0 警告、0 失败，耗时 `0.00s`），覆盖 `800×600` / `1066×709` / `1280×720` / `1920×1080` / `2560×1600` 比例基准、`14×8` 视口组合及退化输入零重叠、最小缩放标题行高、时间/进度边界、缺失与 CJK 副标题、模式循环、`position`/歌词刷新门控、离散字号与滚动钳位。
  5. `tr!` 键一致性扫描（对比 `translations/en.json`、`controls.rs`、`info_section.rs`、`immersive.rs`、`lyrics.rs`）：35 个带默认文本键，0 冲突。
- **未通过 / 环境阻塞（如实记录）**：
  - `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo check --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu` 失败，因为远程 VM 无法解析 `index.crates.io` 且 `/opt/cargo` 无 `registry`/`git` 缓存，实际报错：`failed to get 'gpui' as a dependency of package 'gpui-unofficial v0.231.2' ... can't checkout from 'https://github.com/gpui-ce/gpui-ce': you are in the offline mode (--offline)`。因此本 VM **未完成** GPUI 类型检查、完整应用编译、链接及 `immersive.rs` 既有测试。
  - 编译期注意：`src/ui/lyrics/lrc.rs` 不在白名单且未修改；`parse_lyrics` 移除调用后，`lrc::interpolate_missing_words` 在非 test 编译目标下可能触发一条 `dead_code` 警告（非错误，仓库无 `#![deny(warnings)]`）。
- **未测项**：
  - Linux 完整 `cargo check` / `cargo build` / 真实 Xvfb 窗口交互回归（进出 `f`/`Escape`、播放/暂停、进度与歌词拖动定位、切歌不串旧曲、媒体信息弹层、EQ/队列跳转、`PosterWall`/`KineticLyrics` 互切、`ImmersiveView` 渲染计数不随 position tick 增长）。
  - Windows x64 MSVC/GNU 构建链接、Windows 实机启动/音频/EQ 层级、长 CJK 渲染与字体回退、100%/125%/150% DPI、165Hz 帧时间、内存、功耗、液态玻璃/模糊背景及依赖分发许可放行门。
