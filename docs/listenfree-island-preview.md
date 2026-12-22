# ListenFree 播放浮岛预览补丁（Meliora `0002`）

> **状态声明**：本补丁（`vendor-patches/meliora/0002-listenfree-playback-island.patch`）仅改动隔离预览源码的 3 个 UI 白名单文件。本修订版已原样同步 Dot 在 PR #11 第五轮审查（`35b9ca1f`）中给出的 `Context<T>::observe_keystrokes` 最小 E0593 修复；全新隔离目录重放后的全部 7 个修改文件及 `Cargo.lock` 与 `docs/rust-gpui-smoke.md` 记录的验证副本**逐字节 SHA-256 一致**（可直接复用 Dot 在该指纹副本上的 Linux 完整链接、Xvfb `100 → 36 → 36` / `escape` 回归与 Windows GNU x64 交叉链接证据）。本远程 VM 因无法访问 `index.crates.io` 未重跑 `cargo check`；**Windows 实机启动/出声/MSVC 构建、视觉截图、DPI、165Hz、内存与功耗仍为未测**。最终视觉基准仍以原版 ListenFree 为准；本轮未引入液态玻璃 shader 或任何新依赖/素材。

## 1. 基线与白名单边界

- 开发分支：`dot/rust-gpui`（原建基线 `255cf2f`；Dot 最新验证记录 `35b9ca1f22e321636affccb45d892982961ae0b2`）
- 上游基线：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）+ 隔离补丁 `0001-local-preview-isolation.patch`（Git blob `b52b83fa6a95b5529ae182284c91cb75b2a83b09`，未改动）
- 补丁文件：`vendor-patches/meliora/0002-listenfree-playback-island.patch`（4123 行）
  - Git blob：`701307d90e8ad77f1a297624d082b0b5cb29993a`
  - SHA-256：`08a8c38cd5b2b67c8e936bf2e14f31ce72a4c0ae986e419a3ecb7625323a3611`
- 补丁修改范围（严格限 Issue #10 白名单 3 条路径）：
  - `src/ui/app.rs`（74 行变更：41+ / 33-，含浮岛 dock 挂载及 `MainWindow` 根节点的 `EscapeBack` 捕获守卫）
  - `src/ui/controls.rs`（2955 行变更：2449+ / 506-，含 `rustfmt` 重排、响应式断点函数与单元测试、竖向音量胶囊、`VolumeCommitThrottle` 单次可取消尾沿提交状态机、宿主托管 `volume_drag_state`、四参数 `Context<T>::observe_keystrokes` 音量胶囊 Escape 关闭及 `ClosePopover` 未处理透传、模式循环与右键菜单、折叠胶囊、`ExtrasControls` 及 `play_pause_tooltip` / `stop_after_current_tooltip` / `volume_mute_tooltip` 单一定义复用函数）
  - `src/ui/controls/info_section.rs`（680 行变更：416+ / 264-，新增 `album_name` 后台查询与展示、拆分封面与文本槽位、暴露 `favorite_state`/`toggle_current_like`/`like_action_label`、修正封面悬停预览锚点）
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

- **运行环境**：远程 Linux VM（Ubuntu 24.04.5 LTS x86_64），`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，已安装 target：`x86_64-unknown-linux-gnu`。
- **已通过（AGY 本轮实测）**：
  1. `bash scripts/prepare-meliora-preview.sh` 在全新隔离目录重放 `0002`：`git apply --check`、`git apply`、`git diff --check`、`git apply --reverse --check` 全部退出码 `0`；`git diff --name-only` 确认仅含 `0001` 原有 4 个文件 + 白名单 3 个文件，`0001`（blob `b52b83fa6a95b5529ae182284c91cb75b2a83b09`）未改动。
  2. **全部 8 项 SHA-256 指纹与 `docs/rust-gpui-smoke.md`（提交 `35b9ca1f`）逐字节一致（`sha256sum -c` 全 `OK`）**：
     - `95b6f76e2c542de7d1555442040ba57fa15404e80ea65623957567b92870f774  crates/meliora-core/src/paths.rs`
     - `5250e21dcfa3f1c0e50ea13c79d9c708bbf3641d66d4a7fc853de943a9874f83  crates/meliora-settings/src/scan.rs`
     - `e50cd58a7678092491641a0d0db44a3718e7f9a6c5ecc6712a72fc4a00dbcc5e  src/main.rs`
     - `86b380699eda99fc18af1593ba827e763575abb479e7235e3dfa17de49b11f11  src/tray/windows.rs`
     - `9aa3303476e129371dc636bc87522474800c8f5e6483848ca2a391b89b904883  src/ui/app.rs`
     - `cc39fcb249647ed1fedf99a2e908f5aee45ea5ceba2a0f569c3e94cde1a4da91  src/ui/controls.rs`
     - `f82a070bab56706a0311e3e53b90dc9c869a43bfe5e6c9e99d3bb23a10098ea9  src/ui/controls/info_section.rs`
     - `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2  Cargo.lock`
  3. `rustfmt --edition 2024 --check src/ui/app.rs src/ui/controls.rs src/ui/controls/info_section.rs` 退出码 `0`（`RUSTFMT_OK`）。
  4. 从重放后的 `src/ui/controls.rs` 原样提取纯逻辑函数、`VolumeCommitThrottle`、Escape 守卫谓词与 `#[cfg(test)] mod tests`，以 `rustc --edition=2024 --test -D warnings` 编译运行：**15/15 通过**（0 警告、0 失败，耗时 `0.00s`）。
  5. 历史审查轮次：
     - **首轮（`9dbcff3`）**：修复 `VerticalVolumeSlider::paint` 中 `MouseMoveEvent` 闭包参数捕获及 3 个 `Rc<RefCell<...>>` 闭包 HRTB 推断。
     - **次轮（`c90b611`）**：修复 `E0502` 并消除 7 个重复翻译定义；Dot 完成编译、Windows GNU 链接与 Xvfb 软件音频试播（发现快移停住无尾沿提交）。
     - **第三轮（`048fa03`）**：新增 `VolumeCommitThrottle` 单次可取消尾沿提交；Dot 独立复核 13/13 与三次启动 `100 → 按住 36 → 松手 36`、71 首滚动与 800px 长中文截断，Windows GNU x64 交叉链接通过（PE SHA-256 `22c412b54cd906e2bad07e54bfbc7244de6be209feb1373f57e501cc88860ce4`）；另指出悬停/无子控件焦点时 `Escape` 无法关闭胶囊。
     - **第四轮（`f3e4510`）**：引入 `SecondaryControls` 的 `observe_keystrokes`、`MainWindow` 根 `capture_action(EscapeBack)`、`ClosePopover` 未处理透传及宿主托管 `volume_drag_state`；Dot 复核提取测试 15/15，但全应用编译在 `src/ui/controls.rs:1504` 报 `E0593`（误用 3 参数 `App` 观察者签名且在已借出 `this` 上再次 `weak.update`）。
     - **第五轮（本修订）**：按 Dot 审查评论原样同步 3 处最小修复（删除 `weak_for_escape`；将 `cx.observe_keystrokes(move |event, window, cx| {` 改为四参数 `cx.observe_keystrokes(move |this, event, window, cx| {`；将 `weak_for_escape.update(...)` 整块替换为直接调用 `this.dismiss_volume_capsule_for_window(window_id, cx);`），其余源码与 `33ms` 尾沿逻辑零改动。
- **Dot 已在逐字节相同指纹副本（`35b9ca1f`）上验证的证据**：
  - Debian 13 x64 / Rust 1.100.1：Linux 完整链接（ELF SHA-256 `c574078bd0ef928f2662933fbdd7a708d0a87ba0e2a5a70e4f4456455e3c86ca`）；既有音量回归 `100 → 按住 36 → 松手 36` 两次通过；`LF_SMOKE_SCENARIO=escape bash scripts/smoke-gpui-volume-linux.sh` 两次通过（无子焦点悬停、切到 Tracks 后悬停、移出再移入可重开、命令面板打开时 `Escape` 正常关闭面板不抢占、快移与 `Escape` 同批次 400ms 后关闭且重开读数 `87%` 未回放 `36%`）。
  - Windows GNU x64 / MinGW 14 POSIX：完整交叉链接（PE `232,782,759` 字节，SHA-256 `2acc6fed61217f8b82d2b562bfe948c143f76b4b181ce88f1f75d2e5f7502a53`，临时 FDK 修正已恢复；导入 D3D11/DirectComposition/DirectWrite/MMDevice 等，无额外 MinGW 动态运行库导入）。
- **AGY 本地环境限制**：
  - 本远程 VM 无法解析 `index.crates.io`（`curl: (6) Could not resolve host: index.crates.io`），且 `/opt/cargo` 无 `gpui-ce` git 离线缓存；`cargo check --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu` 报 `can't checkout from 'https://github.com/gpui-ce/gpui-ce': you are in the offline mode (--offline)`，因此 AGY 未在本地完成全应用编译。因重放后的全部 7 个改动文件与 `Cargo.lock` 同 `35b9ca1f` 逐字节一致，请 Dot 核对指纹后复用既有完整链接与回归证据决定是否合并。
- **未测与已知边界**：
  - Windows x64 MSVC 编译链接、Windows 实机启动、音频试播、音量胶囊实机悬停/跨界拖动与 `Escape`、长 CJK 标题渲染与字体回退、合成截图、100%/125%/150% DPI、165Hz 帧时间、内存、功耗及依赖分发许可放行门仍为未测/未完成。
  - **已知上游边界 / 视觉与功能差异**：`ReplayGainButton`（不在白名单）与 `context.rs`（不在白名单）未修改；其中 `context.rs` 未设置独立 `key_context`，因此 `Library` 内部打开的曲目右键菜单在现有 Meliora 中仍会被 `library::EscapeBack` 先于 `CloseContextMenu` 匹配；`ReplayGainButton` 弹层本身不抢焦点且未接入 `ModalActive`，不在本次跨文件修改范围内。其余差异同前：未接入液态玻璃 shader / 边缘高光；收起/展开暂无补间动画与旋转唱片动画；单击封面尚不触发 NowPlaying 连续转场（保留 Meliora 原双击进入沉浸视图）；无“无尽模式”后端与直播波形；`ReplayGainButton` 在 `Compact` 窄窗下的 `⋯` 弹层内嵌二级 popover 仍待 Windows 实机确认定位与点击穿透表现。
