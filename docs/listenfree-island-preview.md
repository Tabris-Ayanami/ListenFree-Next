# ListenFree 播放浮岛预览补丁（Meliora `0002`）

> **状态声明**：本补丁（`vendor-patches/meliora/0002-listenfree-playback-island.patch`）仅改动隔离预览源码的 3 个 UI 白名单文件。上一版（`048fa03`）已由 Dot 完成 Debian 13 完整链接与 Xvfb 同输入音量回归（3 次启动均为 `100 → 按住 36 → 松手 36`）及 Windows GNU x64 交叉链接（PE SHA-256 `22c412b54cd906e2bad07e54bfbc7244de6be209feb1373f57e501cc88860ce4`，未在 Windows 启动/出声）；**本修订版（补入音量胶囊悬停/无子控件焦点下的 Escape 关闭）尚未完成完整 `cargo check` / Xvfb 实机复测 / Windows MSVC 编译 / 视觉或性能验收**。原因见第 6 节。最终视觉基准仍以原版 ListenFree 为准；本轮优先实现可用、顺序正确、窄窗不重叠的浮岛骨架，未引入液态玻璃 shader 或任何新依赖/素材。

## 1. 基线与白名单边界

- 开发分支：`dot/rust-gpui`（原建基线 `255cf2f`；Dot 复核参照 `a720b15`）
- 上游基线：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）+ 隔离补丁 `0001-local-preview-isolation.patch`（Git blob `b52b83fa6a95b5529ae182284c91cb75b2a83b09`，未改动）
- 补丁文件：`vendor-patches/meliora/0002-listenfree-playback-island.patch`
  - Git blob：`3193ffbd2500dec760b1459dcf49fe717c735b13`
  - SHA-256：`4c7813f80e65a80ea0a7bcbf7d368b9e26d2cceb36a30814ef1f53c5c5f3c4ee`
- 补丁修改范围（严格限 Issue #10 白名单 3 条路径）：
  - `src/ui/app.rs`（74 行变更，含浮岛 dock 挂载及 `MainWindow` 根节点的 `EscapeBack` 捕获守卫）
  - `src/ui/controls.rs`（2958 行变更，含 `rustfmt` 重排、响应式断点函数与单元测试、竖向音量胶囊、`VolumeCommitThrottle` 单次可取消尾沿提交状态机、宿主托管 `volume_drag_state`、`observe_keystrokes` 音量胶囊 Escape 关闭及 `ClosePopover` 未处理透传、模式循环与右键菜单、折叠胶囊、`ExtrasControls` 及 `play_pause_tooltip` / `stop_after_current_tooltip` / `volume_mute_tooltip` 单一定义复用函数）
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
| 音量交互 | 悬停向上展开竖向胶囊（`34×144`，圆角 `17`），顶部百分比，竖向滑杆，底部静音按钮；滚轮调节、拖动移出热区仍保持展开 | `volume-control` 悬停/拖动展开 `deferred` 竖向胶囊（`button_size × 144`，圆角 `button_size / 2`）；支持顶部数值（后端回显值）、自研 `VerticalVolumeSlider`（经统一 `VerticalVolumeEvent` 交给宿主 `SecondaryControls` 的 `VolumeCommitThrottle`：点击、跨边界拖动、双击复位 `1.0`、`SLIDER_CHANGE_INTERVAL` 33ms 节流、**窗口内仅合并最新值的单次可取消尾沿提交**、松手去重不重复回放、`600ms` 回显宽限、`pressed_button.is_none()` 取消并清回显宽限防粘滞）、底部静音按钮、全胶囊滚轮（静音/滚轮/折叠/Escape 均取消待发尾沿任务并清空宿主托管 `volume_drag_state`）、`140ms` 关闭防抖（宽限期内 `Escape` 同样立即关闭），以及不抢焦点的 `Escape` 关闭（`cx.observe_keystrokes` 兜底无子控件焦点且 `action == None` 路径 + `MainWindow` 根节点 `capture_action(EscapeBack)` 拦截 `Library` 聚焦路径 + `volume-control`/`ExtrasControls` 未消费 `ClosePopover` 时显式 `cx.propagate()`；受 `owner_window_id`、`ModalActive`、`immersive`、`VOLUME_ESCAPE_BLOCKED_CONTEXTS` 守卫，不抢右键菜单/艺人选择器/下拉/模态框或全局焦点） | 未改 `crates/meliora-ui-core/src/components/slider.rs`（其为横向滑杆）；宿主拥有 `volume_trailing_task: Option<Task<()>>` 与 `_escape_observer: Subscription`，组件销毁时自动 drop 取消/退订且经 `WeakEntity` + 代号守卫；滚轮缩放系数沿用 Meliora 原有 `0.01666666` |
| 收起态胶囊 | `166×62` 圆角 `31`；圆封面 `46×46`（`x=10`）、播放暂停 `42×42`（`x=66`）、展开 `36×36`（`x=120`） | 几何坐标完全一致（`10,8` / `66,10` / `120,13`），UI 内部 `collapsed: Entity<bool>` 控制，**不停播** | 保留 `stop-after-current` 状态点与右键菜单、封面悬停预览及双击沉浸；旋转唱片/位移动画与减少动态留待动效专项任务 |
| 第二行进度区 | 对齐封面右侧：`当前时间` → `进度条` → `-剩余时间` | 对齐封面右侧：`elapsed`（Wide 附 `| duration`）→ `slider("scrubber-back")` → `-remaining` → 分隔线 + 既有 Meliora 扩展入口 | 既有 `Scrubber` 按 `250ms` 量子通知、`immersive` 早退及 `CachedTimeText` 整秒缓存全部保留 |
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
  2. `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustfmt --edition 2024 --check src/ui/app.rs src/ui/controls.rs src/ui/controls/info_section.rs` 退出码 `0`（AST 语法与格式校验通过；同步捕获并修复了新增单测中使用 Rust 2024 保留字 `gen` 的语法问题）。
  3. 从 `src/ui/controls.rs` 原样提取纯逻辑函数、`VolumeCommitThrottle`、Escape 守卫谓词与 `#[cfg(test)] mod tests`，以 `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustc --edition=2024 --test -D warnings` 编译运行：**15/15 通过**（原 6 项布局/模式/音量换算 + 7 项尾沿节流与取消/去重/越界单测 + 新增 2 项 Escape 按键/上下文/窗口/模态/沉浸守卫单测）。
  4. 对照已拉取的 `gpui-ce`（`ae7c411`）源码核对 API 与分发路径：`element.rs:403`（`AnyView` 占 `DispatchNodeId(0)`，`MainWindow` 根 `div()` 为 `DispatchNodeId(1)`）、`window.rs`（`dispatch_key_event`、`dispatch_action_on_node_inner`、`dispatch_keystroke_observers`、`use_keyed_state`）、`div.rs`（`on_hover` 的 `was_hovered` 去重保证 Escape 关掉胶囊后指针不动不会立刻重开、`capture_action` / `on_action`）、`keymap/context.rs`（`KeyContext::contains`）、`platform/keystroke.rs`（`Modifiers::modified`）、`app.rs`（`KeystrokeEvent`）。
  5. **PR #11 首轮审查修订（`9dbcff3`）**：
     - 将 `VerticalVolumeSlider::paint` 中 `MouseMoveEvent` 监听闭包参数 `_window` 改为 `window`，避免捕获外层 `&mut Window`；
     - 为 3 个 `Rc<RefCell<...>>` 闭包补充显式类型标注，消除 `rustc --edition=2024` 下的 HRTB 推断错误。
  6. **PR #11 次轮审查修订（`c90b611`）**：
     - 修复 `E0502`（将 `cx.global::<Theme>()` 移至 `use_keyed_state` 与 `drag_entity.read(cx)` 之后）；
     - 消除 7 个重复翻译定义（`play_pause_tooltip`、`stop_after_current_tooltip`、`volume_mute_tooltip`、`info_section::like_action_label`）；
     - Dot 在 Debian 13 / Rust 1.100.1 完成 `c90b611` 的 `cargo check`、Windows GNU 交叉链接与 Linux Xvfb/llvmpipe + PulseAudio 软件音频试播（发现 33ms 快移停住无尾沿提交的音量问题）。
  7. **PR #11 第三轮审查修订（`048fa03`，Dot 已独立复核）**：
     - 新增 `VolumeCommitThrottle` 与宿主 `volume_trailing_task: Option<Task<()>>`，实现 33ms 节流下的单次可取消尾沿提交与松手去重；
     - Dot 独立复核结论：全新重放与白名单通过、提取测试 13/13、Linux 完整链接并运行 `smoke-gpui-volume-linux.sh`（800×620 三次启动均为 `100 → 按住 36 → 松手 36`，对照旧提交 `100 → 按住 87 → 松手 36`）、71 首合成夹具曲库滚动正常且长中文曲名截断未压住控件、Windows GNU x64 交叉链接通过（PE SHA-256 `22c412b54cd906e2bad07e54bfbc7244de6be209feb1373f57e501cc88860ce4`，未在 Windows 启动/出声）；同时指出悬停展开音量胶囊且无子控件焦点时按 `Escape` 无法关闭。
  8. **PR #11 第四轮审查修订（本修订：修复悬停/无子控件焦点 `Escape` 关闭音量胶囊）**：
     - **根因**：`volume-control` 仅挂载了焦点路径上的 `.on_action(ClosePopover)`。悬停或拖动音量胶囊不会抢夺焦点（`window.focus` 为 `None` 或位于 `Library`），因此 `Escape` 不会沿 `volume-control` 冒泡；且 `AnyView(MainWindow)` 占 `DispatchNodeId(0)`、`MainWindow` 根 `div` 为 `DispatchNodeId(1)`，故仅靠根 `div` 的 `.on_action(ClosePopover)` 在 `window.focus == None` 时也收不到事件；在 `Library` 聚焦时 `library::EscapeBack`（上下文深度 1）还会先于 `ClosePopover`（深度 0）被匹配。
     - **修复（仅改白名单 `src/ui/controls.rs` 与 `src/ui/app.rs`，不修改任何 33ms 尾沿节流逻辑）**：
       - `SecondaryControls` 注册 `cx.observe_keystrokes`（`_escape_observer: Subscription` 随实体自动退订），在 `render` 记录 `owner_window_id`。仅当纯 `Escape`（无修饰键）、`event.action.is_none()`、不在 `VOLUME_ESCAPE_BLOCKED_CONTEXTS`（`SettingsWindow` / `EqualizerView` / `Immersive` / `Dropdown` / `TextInput`）内、且同窗口/胶囊可见（含 `140ms` 关闭宽限期）/未折叠/非沉浸/无 `ModalActive` 时，调用 `dismiss_volume_capsule(cx)` 关闭并取消待发尾沿任务；不抢焦点，也不拦截右键菜单（`CloseContextMenu`）、艺人选择器（`CloseContextMenu`）、下拉（`dropdown::Close`）、模态框（`CloseModal` / `ModalActive`）。
       - `MainWindow` 根 `div`（`src/ui/app.rs`）追加 `.capture_action(EscapeBack)`：仅当 `controls.dismiss_volume_capsule_for_window(window_id, cx)` 返回 `true` 时调用 `cx.stop_propagation()`，避免 `Library` 聚焦状态下悬停/拖动音量按 `Escape` 既关不掉胶囊又误退回上级页面。
       - `volume-control` 与 `ExtrasControls` 的 `.on_action(ClosePopover)` 在未消费时显式调用 `cx.propagate()`。
       - `VerticalVolumeSlider` 改为接收宿主 `SecondaryControls` 托管的 `volume_drag_state: Entity<VerticalVolumeDragState>`（并 `observe_notify` 以保持与 `use_keyed_state` 相同的重绘语义），`cancel_volume_drag(cx)` 同步清空 `dragging` / `released_at`，防止拖动中按 `Escape`/折叠/静音/滚轮后重开仍残留旧滑块态。
     - **独立模拟校验**：`rustc --edition=2024 -D warnings` 编译运行 `observe_keystrokes` + `dismiss_volume_capsule_for_window` 模拟（覆盖跨窗不关、已解析 action 不关、阻断上下文不关、`ModalActive` 不关、同窗悬停+拖动关闭且 drop 尾沿与关闭任务并清 `drag_state`、二次 Escape 无多余 notify、`140ms` 宽限期内立即关闭）：全部断言通过（`ESCAPE_SIM_OK`）。
     - **全 `src/**/*.rs` 静态扫描 `tr!("KEY", ...)`**：未新增任何重复翻译定义（仅剩上游既有的 `CREATE_PLAYLIST`、`KUGOU_LIKE_FAILED`、`RELEASED_DATE`）。
- **未完成 / 阻塞（不得视为已通过）**：
  - `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo check --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu`、`controls::tests` 及 Xvfb 实机复测（**本修订版**）：本远程 VM 的 `/opt/cargo/registry` 为空且 `curl: (6) Could not resolve host: index.crates.io`，离线模式报 `no matching package named 'anyhow' found`。请 Dot 在具备离线缓存的环境复跑完整构建、`controls::tests`、`scripts/smoke-gpui-volume-linux.sh`（确认 33ms 尾沿回归仍为 `100 → 36 → 36`），以及「窗口有焦点无子控件焦点 / `Library` 聚焦 / 右键菜单与模态框打开」各场景的 `Escape` 实机复测。
- **未测**：
  - Windows x64 MSVC 编译链接、启动、音频试播、音量胶囊实机悬停/跨界拖动与 `Escape`、长 CJK 标题渲染与字体回退、合成截图、100%/125%/150% DPI、165Hz 帧时间、内存与功耗。
  - **已知上游边界 / 视觉与功能差异**：`ReplayGainButton`（不在白名单）与 `context.rs`（不在白名单）未修改；其中 `context.rs` 未设置独立 `key_context`，因此 `Library` 内部打开的曲目右键菜单在现有 Meliora 中仍会被 `library::EscapeBack` 先于 `CloseContextMenu` 匹配；`ReplayGainButton` 弹层本身不抢焦点且未接入 `ModalActive`，不在本次跨文件修改范围内。其余差异同前：未接入液态玻璃 shader / 边缘高光；收起/展开暂无补间动画与旋转唱片动画；单击封面尚不触发 NowPlaying 连续转场（保留 Meliora 原双击进入沉浸视图）；无“无尽模式”后端与直播波形；`ReplayGainButton` 在 `Compact` 窄窗下的 `⋯` 弹层内嵌二级 popover 仍待 Windows 实机确认定位与点击穿透表现。
