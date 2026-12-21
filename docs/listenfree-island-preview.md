# ListenFree 播放浮岛预览补丁（Meliora `0002`）

> **状态声明**：本补丁（`vendor-patches/meliora/0002-listenfree-playback-island.patch`）仅改动隔离预览源码的 3 个 UI 白名单文件，**尚未完成完整 `cargo check` / Windows MSVC 编译 / 实机运行 / 音频试播 / 截图或性能验收**。原因见第 6 节“验证结果与环境阻塞”。最终视觉基准仍以原版 ListenFree 为准；本轮优先实现可用、顺序正确、窄窗不重叠的浮岛骨架，未引入液态玻璃 shader 或任何新依赖/素材。

## 1. 基线与白名单边界

- 开发分支：`dot/rust-gpui`（基线提交 `255cf2f`）
- 上游基线：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）+ 隔离补丁 `0001-local-preview-isolation.patch`（Git blob `b52b83fa6a95b5529ae182284c91cb75b2a83b09`，未改动）
- 补丁文件：`vendor-patches/meliora/0002-listenfree-playback-island.patch`
  - Git blob：`88b59194765a9c9407266473d1fe56463d26b308`
  - SHA-256：`a62aa5691aa07f91d4c569c116c54d6aed3a097379dc226fc4b9eb9d1e8a2c99`
- 补丁修改范围（严格限 Issue #10 白名单 3 条路径）：
  - `src/ui/app.rs`（62 行变更）
  - `src/ui/controls.rs`（2248 行变更，含 `rustfmt` 重排、响应式断点函数与单元测试、竖向音量胶囊、模式循环与右键菜单、折叠胶囊、`ExtrasControls` 及 `play_pause_tooltip` / `stop_after_current_tooltip` / `volume_mute_tooltip` 单一定义复用函数）
  - `src/ui/controls/info_section.rs`（680 行变更，新增 `album_name` 后台查询与展示、拆分封面与文本槽位、暴露 `favorite_state`/`toggle_current_like`/`like_action_label`、修正封面悬停预览锚点）
- 未修改：`Cargo.toml`、`Cargo.lock`、`0001` 补丁、控制器、音频、渲染底层、CI 工作流、`crates/`、`assets/`、`translations/`。
- 复用既有公开接口：`Controls::new(cx, show_queue, show_lyrics)`、`InfoSection::new(cx)`、`PlaybackSection::new(cx)`、`SecondaryControls::new(cx, show_queue, show_lyrics)`、`observe_notify`、`playback_toggle_button`（供 `replaygain.rs` 使用）、`VolumeTooltip` / `build_volume_tooltip` 及 `RenderedView` 渲染计数打点均保留原签名。
- 依赖与素材许可：未新增依赖或资产；所用图标（`HEART` / `HEART_FILLED`、`REPEAT` / `REPEAT_ONCE` / `REPEAT_OFF` / `SHUFFLE`、`PLAYLIST`、`VOLUME` / `VOLUME_OFF`、`CHEVRON_DOWN` / `CHEVRON_UP`、`DOTS_VERTICAL`、`LYRICS`、`MICROPHONE`、`MAXIMIZE`、`PREV_TRACK` / `PLAY` / `PAUSE` / `NEXT_TRACK`）全部来自 Meliora 已随附的 Tabler Icons（见上游 `assets/icons/LICENSE`）。

## 2. 与原版 ListenFree 的位置与控件顺序对照

对照基准：[AppShell.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/AppShell.qml)、[FloatingPlayer.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/FloatingPlayer.qml)、[AppTheme.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/AppTheme.qml)。

| 区域 / 参数 | ListenFree 原版基准 | 本补丁 Meliora 浮岛实现 | 差异与原因 |
| --- | --- | --- | --- |
| 浮岛挂载跨度 | 跨侧栏与内容区底部悬浮（`expandedWidth = shell.width - 2 * playerEdgeMargin`） | `src/ui/app.rs` 将 `Controls` 移至 `flex_col_reverse()` 最底层，跨越左侧栏与主内容区；高度随展开/收起自适应 | 采用 dock 行而非 `absolute` 覆盖层，避免遮挡 `sidebar.rs` 底部设置/主题/折叠按钮及列表末行（白名单禁止修改 `sidebar.rs` / `library`） |
| 外边距 / 尺寸 / 圆角 | 展开高 `80`，边距 `14`，圆角 `18`；收起 `166 × 62`，圆角 `31` | 展开高 `80`，Wide/Medium 边距 `14`（Compact `12` / UltraCompact `8`），圆角 `18`；收起 `166 × 62`，圆角 `31`，左下停靠 | 使用 Meliora 现有 `theme.background_secondary` + `theme.elevated_border_color` + `shadow_md()`，不含液态玻璃 shader |
| 左侧曲目区 | 封面 `52×52`（圆角 `11`、左距 `14`、垂直居中）→ 曲名（14px SemiBold）→ `歌手 / 专辑`（11px） | 封面 `52×52`（Compact `48` / UltraCompact `44`、圆角 `11`、左距 `inner_pad_x`、垂直居中）→ 曲名（14px SemiBold）→ `歌手 / 专辑`（11px）+ 采样率徽章 | 专辑名优先取 `metadata.album`，缺失时在 `spawn_library_resolve` 后台调用 `get_album_by_id`（`album.title.0.clone()`，零额外 UI 线程阻塞）；悬停预览改为 `Anchor::BottomLeft` + `snap_to_window_with_margin(8.0)` 防止左侧裁切；保留双击进入沉浸视图（单击展开 NowPlaying 连续动效留待独立任务） |
| 中间走带区 | 水平居中，左到右：`上一首 / 播放暂停 / 下一首`（`34×34` 圆形） | `PlaybackSection` 严格仅含 `header-prev-button`、`header-play-button`、`header-next-button`；窗口够宽时在整条浮岛几何中心对齐 | 保留 `stop-after-current` 红点提示及右键菜单；`Shuffle`/`Repeat` 已按 ListenFree 顺序合并到右侧“模式”按钮 |
| 右侧功能区（第一行） | 左到右严格 5 键：`收藏 / 模式 / 队列 / 音量 / 收起`（`34×34` 圆形） | `SecondaryControls` 严格仅含 5 键：`info-like`、`floating-mode-button`、`queue-button`、`volume-button`、`floating-collapse-button` | `info-like` 直接复用 `InfoSection` 的喜欢状态与 `toggle_current_like`（零重复 DB 查询）；`模式` 按钮左键循环（关闭/列表循环/单曲循环/随机），右键菜单保留 Shuffle、Off（`!always_repeat`）、Repeat、Repeat One、Stop After Current。上游播放引擎尚无“无尽模式”，故**未伪造**无尽模式空按钮 |
| 音量交互 | 悬停向上展开竖向胶囊（`34×144`，圆角 `17`），顶部百分比，竖向滑杆，底部静音按钮；滚轮调节、拖动移出热区仍保持展开 | `volume-control` 悬停/拖动展开 `deferred` 竖向胶囊（`button_size × 144`，圆角 `button_size / 2`）；支持顶部数值、自研 `VerticalVolumeSlider`（点击、跨边界拖动、双击复位 `1.0`、`SLIDER_CHANGE_INTERVAL` 33ms 节流 + 松手补发、`600ms` 回显宽限、`pressed_button.is_none()` 防粘滞）、底部静音按钮、全胶囊滚轮、`140ms` 关闭防抖与 `Escape`（`ClosePopover`）收起 | 未改 `crates/meliora-ui-core/src/components/slider.rs`（其为横向滑杆），因此在 `src/ui/controls.rs` 内对齐同款防抖/宽限语义实现竖向滑杆；滚轮缩放系数沿用 Meliora 原有 `0.01666666` |
| 收起态胶囊 | `166×62` 圆角 `31`；圆封面 `46×46`（`x=10`）、播放暂停 `42×42`（`x=66`）、展开 `36×36`（`x=120`） | 几何坐标完全一致（`10,8` / `66,10` / `120,13`），UI 内部 `collapsed: Entity<bool>` 控制，**不停播** | 保留 `stop-after-current` 状态点与右键菜单、封面悬停预览及双击沉浸；旋转唱片/位移动画与减少动态留待动效专项任务 |
| 第二行进度区 | 对齐封面右侧：`当前时间` → `进度条` → `-剩余时间` | 对齐封面右侧：`elapsed`（Wide 附 `| duration`）→ `slider("scrubber-back")` → `-remaining` → 分隔线 + 既有 Meliora 扩展入口 | 既有 `Scrubber` 按 `250ms` 量化通知、`immersive` 早退及 `CachedTimeText` 整秒缓存全部保留 |
| 既有 Meliora 扩展入口 | ListenFree 原版无 ReplayGain / 独立桌面歌词按钮 | `ExtrasControls` 放在进度行尾端（不打断第一行 5 键顺序）：保留 `lyrics-button`、`desktop-lyrics-button`、`immersive-button` 及 `ReplayGainButton`（`rg-button`） | `>= 880px` 平铺紧凑 `22×22` 按钮（注：`ReplayGainButton` 沿用既有 `25×25 + mt(2)` 外观，因 `replaygain.rs` 不在白名单）；`< 880px` 自动收进 `island-extras-button`（`⋯`）向上弹层，保证所有既有入口 100% 可达 |

## 3. 五态与交互行为核查（静态/逻辑核对，非实机截图）

| 场景 | 预期行为 | 热键 / 命中区 / 拖动语义变化 |
| --- | --- | --- |
| 无曲（`PlaybackState::Stopped`） | 左侧显示占位封面、`APP_NAME` + `"Nothing playing"`；进度条 `0.0`，时间 `00:00` / `-00:00`；右侧 5 键位置固定，`info-like` 置灰不可点（无空动作）；模式/队列/音量/收起仍可用 | `seek_to_fraction` 维持 `duration_ms == 0` 或 `Stopped` 拦截，不发 seek |
| 暂停（`PlaybackState::Paused`） | 显示封面（无播放高亮描边）、曲名、`歌手 / 专辑`、采样率徽章；中间显示 `PLAY`；`info-like` 可切换喜欢；可拖动进度定位 | 热键不变（`assets/keybinds.json` 与 `global_actions.rs` 未改） |
| 播歌（`PlaybackState::Playing`） | 封面带播放态描边与阴影；中间显示 `PAUSE`；进度条按 `250ms` 量子刷新，其余区域不被位置 tick 唤醒重绘 | `Slider` 预览气泡、33ms 节流、松手补发及 600ms 回显宽限全部保留 |
| 长 CJK 标题 / 歌手 / 专辑 | `info-section-context` 外壳、`info-section`、`info-section-track-name`、`info-section-subtitle`、`info-section-artist-name`、`info-section-album-name` 均带 `min_w(0)` + `overflow_x_hidden` + `text_ellipsis`，并在 tooltip 展示完整文本；不挤压中/右按钮 | 曲名和专辑名点击导航至专辑，歌手点击导航至艺术家，右键菜单保持 `InfoSectionContextMenu` |
| 窄窗口（`800px` 最小窗宽及 `< 640px` 防御下限） | `Compact`（`640..880`）缩小按钮至 `32×32`、封面至 `48×48`，收起 4 个扩展按钮至 `⋯` 弹层；`UltraCompact`（`< 640`）缩小按钮至 `28×28`、取消对称居中改左弹性收缩、采样率并入曲名 tooltip；全部功能仍可达且零重叠 | 进度条 `h(6)` + 上下各 `4px` 命中留白，与第一行 `40px` 按钮区有 `6px` 净距，无命中重叠 |

## 4. 响应式断点表

| 档位（`IslandTier`） | 视口宽度 (px) | 外边距 / 内边距 | 封面 / 槽宽 | 按钮直径 | 间距（走带 / 右组 / 段间） | 对称居中 | 显示总时长 / 采样率徽章 | 扩展入口形态 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Wide` | `>= 1040` | `14 / 14` | `52 / 64` | `34` | `12 / 10 / 16` | 是 | 是 / 是 | 进度行尾端平铺 |
| `Medium` | `880..1040` | `14 / 14` | `52 / 64` | `34` | `10 / 8 / 12` | 是 | 否 / 是 | 进度行尾端平铺 |
| `Compact` | `640..880` | `12 / 12` | `48 / 58` | `32` | `8 / 6 / 10` | 视剩余宽度动态判断（`640..880` 为是） | 否 / 是 | `⋯` 向上弹层 |
| `UltraCompact` | `< 640` | `8 / 10` | `44 / 52` | `28` | `4 / 4 / 6` | 否（左侧弹性收缩防重叠） | 否 / 并入 tooltip | `⋯` 向上弹层 |

> 几何非重叠测试覆盖 `[480, 560, 639, 640, 720, 800, 879, 880, 960, 1040, 1280, 1600, 2560]` px 以及 `NaN`、负数退化输入。

## 5. 可复核重放步骤

```bash
bash scripts/prepare-meliora-preview.sh ../meliora-island-preview
git -C ../meliora-island-preview apply --check -- "$PWD/vendor-patches/meliora/0002-listenfree-playback-island.patch"
git -C ../meliora-island-preview apply -- "$PWD/vendor-patches/meliora/0002-listenfree-playback-island.patch"
git -C ../meliora-island-preview diff --check
git -C ../meliora-island-preview apply --reverse --check -- "$PWD/vendor-patches/meliora/0002-listenfree-playback-island.patch"
```

在有 `crates.io` 访问权限的环境补跑编译与单测：

```bash
# Linux（因上游 rust-toolchain.toml 钉了 windows-msvc）
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo check --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo test --locked --no-default-features --bin meliora controls::tests --target x86_64-unknown-linux-gnu

# Windows x64 MSVC
cargo check --locked --no-default-features --bin meliora --target x86_64-pc-windows-msvc
cargo test --locked --no-default-features --bin meliora controls::tests --target x86_64-pc-windows-msvc
```

## 6. 本轮实际验证结果与环境限制

- **运行环境**：远程 Linux VM（Ubuntu 24.04 x64），`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，已安装 target：`x86_64-unknown-linux-gnu`。
- **已通过**：
  1. `bash scripts/prepare-meliora-preview.sh` 在全新隔离目录重放 `0002`：`git apply --check`、`git apply`、`git diff --check`、`git apply --reverse --check` 全部退出码 `0`；3 个改动文件与工作副本逐字节一致（`cmp` 通过）；`diff --name-only` 确认仅含 `0001` 原有 4 个文件 + 白名单 3 个文件。
  2. `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustfmt --edition 2024 --check src/ui/app.rs src/ui/controls.rs src/ui/controls/info_section.rs` 退出码 `0`（AST 语法与格式校验通过）。
  3. 从 `src/ui/controls.rs` 原样提取纯逻辑函数与 `#[cfg(test)] mod tests`，以 `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustc --edition=2024 --test -D warnings` 编译运行：**6/6 通过**（`responsive_breakpoints_classify_expected_tiers`、`layout_never_overlaps_across_viewport_widths`、`layout_sanitizes_invalid_viewport_width`、`playback_mode_cycle_covers_all_states_and_respects_always_repeat`、`vertical_volume_clamps_and_rejects_degenerate_bounds`、`wheel_volume_delta_matches_existing_scale`）。
  4. 对照已拉取的 `gpui-ce`（`ae7c411`）及 Meliora 各 crate 源码静态复核交叉 API 签名（首轮捕获并修复了 `volume-control` 缺少 `.id()` 与 `DBString` 需用 `.title.0.clone()` 两个问题）。
  5. **PR #11 首轮审查修订**：
     - 根据 Dot 审查反馈，将 `VerticalVolumeSlider::paint` 中 `MouseMoveEvent` 监听闭包参数 `_window` 改为 `window`，避免把外层 `paint` 的 `&mut Window` 借用捕获进 `'static` 监听器；
     - 独立最小化复现（`rustc --edition=2024 -D warnings`）进一步发现 `VerticalVolumeSlider` 构造处 3 个 `Rc::new(RefCell::new(...))` 闭包在未显式标注参数类型时触发 `implementation of FnMut is not general enough`（HRTB 生命周期推断失败），已补齐显式类型标注（`|v: f32, _: &mut Window, cx: &mut App|`、`|_: &mut Window, cx: &mut App|`、`move |dragging: bool, cx: &mut App|`）并复测通过（`-D warnings` 零警告）。
  6. **PR #11 次轮审查修订（回应 Dot Debian 13 / Rust 1.100.1 `cargo check` 反馈）**：
     - 修复 `E0502`：将 `VerticalVolumeSlider::paint` 中 `let theme = cx.global::<Theme>();` 移至 `window.use_keyed_state(...)` 与 `drag_entity.read(cx)` 计算 `display_value` 之后、`window.set_cursor_style` / `window.paint_quad` 绘制前；用独立借用模型复现旧位置确报 `E0502`，新位置与 4 个文案辅助函数在 `rustc --edition=2024 -D warnings` 下通过；
     - 消除 7 个重复翻译定义（`PAUSE`、`PLAY`、`STOP_AFTER_CURRENT_TOOLTIP`、`UNMUTE`、`MUTE`、`UNLIKE`、`LIKE`），未改任何既有 key，未提交生成翻译文件：
       - `src/ui/controls.rs` 新增 `play_pause_tooltip`（复用 `PAUSE` / `PLAY`）、`stop_after_current_tooltip`（复用 `STOP_AFTER_CURRENT_TOOLTIP`）、`volume_mute_tooltip`（复用 `UNMUTE` / `MUTE`）；
       - `src/ui/controls/info_section.rs` 新增 `pub(super) fn like_action_label`（保留 `UNLIKE` / `LIKE` 原文件单一定义），并在 `InfoSection::like_button` 与 `SecondaryControls::render` 中共用。
       - 静态扫描 `src/**/*.rs` 确认上述 7 个 key 的带默认串定义数均为 `1`（仅剩上游未触碰的 `CREATE_PLAYLIST`、`KUGOU_LIKE_FAILED`、`RELEASED_DATE`）。
- **未完成 / 阻塞（不得视为已通过）**：
  - `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo check --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu`：Dot 在 Debian 13 x64 / Rust 1.100.1 对上一版（`9dbcff3c`）在本地移走 `Theme` 借用后已报通过，但**本修订版尚未完成完整应用 `cargo check` 复跑**；本远程 VM 仍无法解析 `index.crates.io` 且本地 Cargo registry 缓存为空，请 Dot 复跑完整 `cargo check`（确认无 `E0502` 且上述 7 条重复定义告警消失）与 `controls::tests`。
- **未测**：
  - Windows x64 MSVC 编译链接、启动、音频试播、音量胶囊真实悬停/跨界拖动、长 CJK 标题渲染与字体回退、合成截图、100%/125%/150% DPI、165Hz 帧时间、内存与功耗。
  - **已知视觉/功能差异（留待后续任务）**：未接入液态玻璃 shader / 边缘高光；收起/展开暂无补间动画与旋转唱片动画；单击封面尚不触发 NowPlaying 连续转场（保留 Meliora 原双击进入沉浸视图）；无“无尽模式”后端与直播波形；`ReplayGainButton` 在 `Compact` 窄窗下的 `⋯` 弹层内嵌二级 popover 需实机确认定位与点击穿透表现。
