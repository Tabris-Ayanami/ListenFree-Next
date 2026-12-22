# ListenFree 播放队列面板与定位当前曲目（补丁 0008）

基于固定上游 [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4)（`d536f5d405ef69b8b800bfb32e76700fbb10d9e4`）与 `dot/rust-gpui`（基线 `79df09d7c4116a23ec8666525de2855ffd11be29`）默认重放的 `0001`–`0007`、`0010` 补丁，新增独立增量补丁 [`vendor-patches/meliora/0008-listenfree-queue-panel.patch`](../vendor-patches/meliora/0008-listenfree-queue-panel.patch)。

UI 与交互基准为旧版 [QueuePanel.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/QueuePanel.qml)、[SongRow.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/SongRow.qml) 与 [AppShell.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/AppShell.qml)。队列浮层位置（`58px` 顶边 / `390px` 常规宽 / 详情 `<=520px` 遮罩与出入动画）留待 Dot 在后续 `AppShell` 集成；本补丁仅实现独立队列面板内容与 `RightSidebar` 独立容器/宽度适配，且仅维护单个 `Queue` 实体。

## 1. 白名单与指纹

- **仓库变更文件（2 个）**：
  - `vendor-patches/meliora/0008-listenfree-queue-panel.patch`（`3467` 行，`+2237 / -807`，Git blob `a2d38e2e6714e8c27341bedd31d2551e098b547b`，SHA-256 `ff046063b1ac4ca991955124d440f7914102fc7a1113e3286daa93f8b1b39ae2`）
  - `docs/listenfree-queue-panel-preview.md`
- **上游触及文件（3 个，与 `0001`–`0007`、`0010` 及最新 `dot/rust-gpui` 的 `0011`–`0012` 零重叠）**：
  - `src/ui/queue.rs`（SHA-256 `47855974674ef1be832b8958746b6ff3217cc8224d036653f821b969fd0bd2a9`）
  - `src/ui/queue/listenfree_queue_layout.rs`（新增，纯 Rust 无 `gpui`/`meliora_*` 依赖；SHA-256 `2560793220d69781de79e8bae88b6fb7477fc252eb7a2bcb9c20aa4bd69c8542`）
  - `src/ui/right_sidebar.rs`（SHA-256 `8bab30a4d4aeec735915d0e5e99498592e5f3b400c124daabc8a7f1819281f58`）
- **未修改**：`app.rs`、`controls`、`immersive`、`lyrics`、`library`、共享组件、全局主题/GPU、`Cargo.toml`/`Cargo.lock`（SHA-256 仍为 `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2`）、播放核心、音源、工作流、`translations/*.json` 及既有补丁。
- **保留公开接口**：`Queue::new(cx, show_queue)` 与 `RightSidebar::render(cx, show_queue, show_lyrics)` 签名不变，继续复用同一 `Queue` 实体。

## 2. 实现对照

| 区域 | 参照要求 | 本补丁实现 |
| --- | --- | --- |
| 头部布局 | 20px 标题 + 同行曲数、`30px` 高清空列表/定位当前歌曲胶囊按钮、20px 边距与分割线 | `HEADER_TITLE_FONT_SIZE=20`、`HEADER_COUNT_GAP=9`、`HEADER_COUNT_FONT_SIZE=12`、`HEADER_PILL_HEIGHT=30`、`HEADER_PILL_RADIUS=15`、`HEADER_PILL_GAP=7`、`HEADER_PADDING_X_REGULAR=20`、`DIVIDER_INSET_REGULAR=20`；`< 480px` 自动拆为两行头部，`>= 480px` 单行排列；`< 340px` 收紧到 `16px` 边距，避免 `225px`–`275px` 窄宽裁切 |
| 时长摘要 | 保留现有时长元数据，加载中不得把部分总时长当作完整总时长 | 新增 `classify_queue_duration` 并把 `cached_duration` 缓存键补全为 `(queue_len, summary_total, pending_count)`（修复原 `(queue_len, summary_total)` 在 `0s` 曲目落地时未刷新的问题）；空队列仅显示曲数，加载中无已知秒数显示 `• --:--`、部分已知显示 `• <dur>+`，并附加载进度 tooltip |
| 胶囊禁用态 | 无曲禁用清空；无有效当前项禁用定位 | `valid_current_index` 严格排除 `Stopped` 态 `position=0` 哨兵及越界索引；禁用时 `opacity 0.45`、`cursor_default`、无 hover 且不挂载点击处理器（回调内再次核验 live 队列） |
| 定位当前歌曲 | 复用既有 `scroll_handle` / `SmoothScrollFollow`，显式定位支持立即/减弱动效居中，未打开或无有效当前项不发多余绘制 | 新增 `Queue::locate_current`：关闭态或无有效当前项直接返回且取消 pending/动画；视口已测量时通过 `compute_centered_scroll_top`（整 CSS px 取整防字形图集亚像素泄漏）调用 `jump_to`，位移 `<= 0.1px` 时不通知；视口未测量时置位 `manual_locate_pending` 并仅排 1 帧（不受悬停取消影响）；`follow_current_pending` 增加 `show_queue` 与 `valid_current_index` 门控 |
| 圆角 SongRow | 约 60–62px、序号/播放、真实封面、曲名歌手两行、专辑/时间、逐行移除、无每行大面积玻璃 | 固定槽高 `QUEUE_SLOT_HEIGHT=62.0`（内含 `py(1.5)` 与 `radius=10` 圆角胶囊，视觉高 `59px` + `3px` 间距，与 `drag_drop::calculate_drop_target` 坐标严格一致）；前导 `#` 序号在悬停且可用时切换为独立 `PLAY` 按钮；封面槽采用与已验收本地歌曲行 `0006` 一致的绝对层叠加：`MUSIC` 占位图标在 `.relative()` 容器内独立居中，`managed_image(("queue-art", item_uid), key).absolute().inset_0().w(px(metrics.cover_size)).h(px(metrics.cover_size)).object_fit(ObjectFit::Cover).rounded(px(metrics.cover_radius)).thumb()` 不参与 flex 排版（修复首轮评审中 `.size_full()` 被 `MUSIC` 挤偏裁切的阻断），仅 `Playing` 态在最上层居中叠三段电平条，`Paused`/`Playing` 均保持左侧 `3px` 强调条与 `queue_item_current` 底色（曲名维持高对比 `theme.text`） |
| 专辑名获取 | 不在渲染每帧遍历全队列或新增热路径 DB/文件 I/O | 仅在 `QueueItem::new` 构造时读一次内存 `Models::album_cache`，未命中时派发单次异步 `meliora_core::RUNTIME.spawn(db::get_album_by_id)`，返回后经 `WeakEntity` 更新缓存与当前行；`render` 仅读 `self.album_name` 或纯内存 `album_cache`。窄/紧凑（行宽 `< 620px`，含 `390px` 与 `520px`）合并 `歌手 · 专辑` 到第二行；宽屏（行宽 `>= 620px`）显示独立专辑列 |
| 交互与防错位 | 普通点击播放，保留 Ctrl/Shift 多选、拖拽、右键、真实下一首与逐行移除；防过期索引与租约重入 | 覆盖 `queue_select_on_click` 对默认点击的阻塞：`resolve_queue_click_action` 令普通点击直接 `jump`（匹配旧 `QueuePanel.qml`），Ctrl/Cmd 与 Shift 保留多选（Shift 锚点取 live 活动索引），不可用或拖拽中忽略点击；点击、悬停播放、下一首、逐行移除、右击选中与右键菜单开窗全部按 `item_uid` 实时解析 `live_idx`（绝不回退 `0`），移除菜单继续保留 `remove_snapshot` + `queue_slot_matches` 双重校验；悬停操作槽（收藏 `toggle_like` + 下一首按 ListenFree `portable_session.cpp` 语义执行 `move_item`，不伪造下载）在 `< 340px` 隐藏以保曲名可读，逐行 `×` 移除按钮始终可达并 `stop_propagation()`；宽度探测通过 `canvas` + `cx.defer` + `WeakEntity` 延迟更新，避免租约内重入 |
| 空态与拖放容器 | 空列表提示且保留拖放/滚动虚拟化 | 列表外边距移到 `#queue-list-container` 外层，保证 `#queue-list-container` 零 padding、边界与 `uniform_list` 原点重合；空队列覆盖 `IMMERSIVE_QUEUE_EMPTY` 居中提示（不拦截拖拽投放）；继续保留 `uniform_list`、`VIEW_KEEP_AROUND` 修剪、`queue_metadata::gc_retaining`、`InternalDragLedger` 指纹账本与 13 条既有队列单测 |
| `RightSidebar` 适配 | 独立 queue 容器与宽度适配 | 保留 `QUEUE_MIN_WIDTH=225`、`QUEUE_MAX_WIDTH=800`，双击手柄复位值改为 `PANEL_REGULAR_WIDTH=390`，补 `bg(theme.background_secondary)` 与 `min_w(0)/min_h(0)` 防止窄宽溢出 |

## 3. i18n 键审计

- **仅引用既有键（无重复默认值定义）**：`IMMERSIVE_QUEUE_EMPTY`、`PLAY_NOW`、`UNKNOWN_ALBUM`、`UNKNOWN_TRACK`、`UNKNOWN_ARTIST`、`LIKE`、`UNLIKE`、`PLAY_NEXT`、`REMOVE_FROM_QUEUE`（行移除按钮 tooltip）、`CLOSE`、`ADD_TO_PLAYLIST`。
- **沿用 `queue.rs` 既有唯一定义**：`QUEUE_TITLE`、`CLEAR_QUEUE`、`REMOVE_FROM_QUEUE`（右键菜单）、`QUEUE_REMOVE_CANCELLED_STALE`、`QUEUE_SUMMARY_TRACKS`、`REMOVE_N_FROM_QUEUE`、`GO_TO_ALBUM`、`GO_TO_ARTIST`。
- **新增唯一键（各仅定义 1 次，未改 `translations/*.json`）**：
  - `QUEUE_LOCATE_CURRENT`（默认 `"Locate current"`）
  - `QUEUE_DURATION_LOADING_TOOLTIP`（默认 `"Total duration is still loading ({{resolved}}/{{total}})"`）
- **全目录正则审计结果（重放后）**：
  - `src`：`defs=421, refs=76, dups=3, missing=3`；触及的 3 个文件 **0 重复定义、0 缺失定义**（既有 3 组重复位于 `kugou.rs`、`add_to_playlist.rs`/`update_playlist.rs`、`release_view.rs`；既有 3 个 `ACTION_*` 引用位于 `controls.rs`/`immersive.rs`/`about.rs`）。
  - `crates/meliora-ui-core/src`：`defs=14, refs=1, dups=0, missing=0`。

## 4. 环境与实际验证结果

- **运行环境**：Ubuntu 24.04.5 LTS x86_64（内核 `6.18.65`）、`rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0 (3acc79c0c 2026-11-05)`、`rustfmt 1.11.0-stable (0ef1bc3860 2026-11-09)`、`Python 3.12.16`。
- **已执行并通过**：
  1. 既有补丁重叠检查（`0001`–`0007`、`0010`）：**`NO_OVERLAP_WITH_EXISTING_PATCHES`**。
  2. 新增行卫生扫描（`todo!`、`unimplemented!`、`dbg!`、`println!`、`eprintln!`、`.unwrap()`）：**`0` 命中**。
  3. 含空格全新目录重放 `scripts/prepare-meliora-preview.sh` + `0008` 的 `git apply --check` / `git apply` / `git diff --check` / `git apply --reverse --check`：**全通过**（`APPLY_DIFF_REVERSE_OK`）。
  4. 重放目录 3 文件 `rustfmt --edition 2024 --check`（在含 `rust-toolchain.toml` 目录外调用以避开工具链 tuple 解析报错）：**通过**（`REPLAY_RUSTFMT_OK`）。
  5. 重放目录 `rustc --edition=2024 --test -D warnings src/ui/queue/listenfree_queue_layout.rs`：**10/10 通过**（0 警告、0 失败，耗时 `0.00s`），覆盖 QML 头部/列表/空态/定位常量、`225`/`275`/`390`/`520`/`644`/`0`/`NaN` 布局模式、各宽度可读曲名余量、紧凑/宽屏副标题拼接、时长空/加载中/部分/完整与防御性钳制、停播哨兵与按钮禁用、居中滚动钳制与未测量拒绝、UID 重排/删除不回退 `0`、普通点击播放与拖拽/修饰键门控、`play_next_move_target` 对齐 ListenFree。
  6. 宿主模拟测试 `host_queue_sim.rs`（`rustc --edition=2024 --test -D warnings -A dead_code`）：**14/14 通过**（含 10 条模块测试 + 4 条宿主模拟：非 `Copy` `Arc<str>` 版 `SharedString` 借用对照、`pending_count 1→0` 且 `0s` 时长缓存键翻转、`RefCell` 延迟宽度探测防借用 panic、重排删除后 UID 定位与 `play_next`/512 首居中计算）。
  7. i18n 全目录正则审计：触及文件 **0 重复 / 0 缺失**。

### 复现命令（宿主可运行部分）

```bash
REPLAY="/tmp/meliora replay check"
rm -rf "$REPLAY"
bash scripts/prepare-meliora-preview.sh "$REPLAY"
git -C "$REPLAY" apply --check -- "$PWD/vendor-patches/meliora/0008-listenfree-queue-panel.patch"
git -C "$REPLAY" apply -- "$PWD/vendor-patches/meliora/0008-listenfree-queue-panel.patch"
git -C "$REPLAY" diff --check
git -C "$REPLAY" apply --reverse --check -- "$PWD/vendor-patches/meliora/0008-listenfree-queue-panel.patch"
(cd /tmp && rustfmt --edition 2024 --check "$REPLAY/src/ui/queue.rs" "$REPLAY/src/ui/queue/listenfree_queue_layout.rs" "$REPLAY/src/ui/right_sidebar.rs")
rustc --edition=2024 --test -D warnings "$REPLAY/src/ui/queue/listenfree_queue_layout.rs" -o /tmp/test_queue_layout && /tmp/test_queue_layout
```

## 5. PR #19 首轮审查修订（2026-12-22）

针对 Dot 对旧 head `4b5cb34439a6214b5304de576dc8b5a8a50a507e` 的审查意见，仅在 `src/ui/queue.rs` 做两处最小修改（`listenfree_queue_layout.rs` 与 `right_sidebar.rs` 哈希不变）：

1. **`QueueItem::render` 封面绝对层修复**：将 `managed_image(("queue-art", item_uid), key)` 由 `.size_full()` 改为 `.absolute().inset_0().w(px(metrics.cover_size)).h(px(metrics.cover_size))`，对齐已验收的 `0006` 本地歌曲行层叠方式（不新增包裹层，不改动 `ElementId`、`thumb()`、`object_fit` 或 `ManagedImage` 回收生命周期），避免与居中 `MUSIC` 占位图标同处 flex 行导致封面向右挤偏和裁切；缺图/加载中仍显示居中 `MUSIC` 占位，播放电平遮罩仍在最上层居中。
2. **移除无用导入**：删除 `src/ui/queue.rs` 中未使用的 `QueueRowMetrics` import。

- **本轮实际复测（新补丁）**：
  - 含空格新目录 `scripts/prepare-meliora-preview.sh`（`0001`–`0007`、`0010`）+ `0008` 的 `git apply --check` / `git apply` / `git diff --check` / `git apply --reverse --check`：**通过**（`REPLAY_BASE_OK`）。
  - 额外叠加最新 `origin/dot/rust-gpui` 的 `0011-listenfree-clear-queue.patch` 与 `0012-root-test-entry.patch` 兼容性检查：**通过**（`REPLAY_WITH_0011_0012_OK`、`REVERSE_0008_OVER_0011_0012_OK`）。
  - 重放目录 3 文件 `rustfmt --edition 2024 --check`：**通过**（`RUSTFMT_OK`）。
  - 重放目录 `rustc --edition=2024 --test -D warnings src/ui/queue/listenfree_queue_layout.rs`：**10/10 通过**（0 警告、0 失败，`0.00s`）。

## 6. 未测与已知限制

- **新 head 尚未在本 VM 执行完整编译与 GUI 复核**：当前 VM 无 crates.io 依赖缓存（无 `/home/antigravity/.cargo`，`/opt/cargo` 仅含工具链），本轮未运行新 head 的 `cargo check --locked --no-default-features --bin meliora`、`ui::queue` 23/23 单测、真实 GPUI 截图复测（真实封面完整不裁、无图占位、播放遮罩）或 Windows GNU/MSVC 构建。Dot 此前在旧 head `4b5cb344` 上的 Linux/Windows 链接与 GUI 回归仅代表旧 head，新 head 待 Dot 独立复核。
- **未测 Windows 实机指标**：Windows x64 启动、WASAPI 输出、100%/125%/150% DPI、2560×1600 / 165Hz 帧时间、GPU/CPU/内存/功耗及分发许可门均**未测**。
- **翻译待补**：新增键 `QUEUE_LOCATE_CURRENT` 与 `QUEUE_DURATION_LOADING_TOOLTIP` 按白名单约束未改动 `translations/zh-CN.json`，在简体中文界面下会暂回退英文默认文案，待 Dot 后续统一补译。
- **AppShell 浮层未接入**：本补丁不包含旧版 `AppShell.qml` 中的 `58px` 顶边浮层位置、详情模式 `<=520px` 遮罩及滑入/滑出动画，亦未修改 `queue_select_on_click` 设置项定义（当前队列面板普通点击按旧版 `QueuePanel.qml` 语义直接播放）。
- **无可用性重扫**：沿用 `QueueItem` 既有策略，仅在构造时做一次 `is_track_path_available` 判定；未在 `render` 中引入逐帧文件 stat。

## Dot 集成验收（2026-12-22）

PR #19 精确修订 head `54e4a1872cff2cd87428593f9fadcc2709472fcc`，已合并 `2e87f1dac18bd34e822e4dc0fdbc52ac2e20eb8c`；默认重放按编号 0008 后 0010–0012。独立实际 Linux root 158 passed / 0 failed / 7 ignored，其中队列 23/23；真实 Linux GPUI 515 首合成曲库，275/390/660px 真实封面与无图/播放遮罩正确，暂停定位、移除、清空持久化通过。完整 Windows GNU x64 dev PE 236993881 bytes，SHA-256 `759d55bbccf5c1633f4e17a6e33351017b3497f6e7a3657980dc806a05b1af20`，FDK 原头恢复，portable marker 存在。未执行 Windows 实机、未许可分发；UI 最终材质、AppShell 浮层与高刷功耗仍待验收。
