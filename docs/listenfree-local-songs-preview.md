# ListenFree 本地歌曲页预览补丁（Meliora `0006`）

> **状态声明**：本补丁（`vendor-patches/meliora/0006-listenfree-local-songs.patch`）仅改动 Issue #14 上游白名单中的 7 个路径（含新增纯逻辑模块 `src/ui/library/listenfree_song_layout.rs`），基于最新 `dot/rust-gpui`（`674cc6e6d8d2af0caf8e1160e64b6d7b10982318`）与 `bash scripts/prepare-meliora-preview.sh` 默认重放的 `0001`/`0002`/`0003`/`0004`/`0005`/`0007`。本远程 VM 无法解析 `index.crates.io` 且 `/opt/cargo` 无 `registry`/`git` 缓存，**未运行** `cargo check` / `cargo build` / `Xvfb` 图形交互与音频测试；请 Dot 在云端复跑完整构建、合成曲库交互回归与 Windows 交叉链接。**Windows 实机、MSVC 原生构建、高刷（2560×1600 / 165Hz）、GPU/CPU/内存/功耗及分发许可门均为未测/未完成**。

## 1. 基线、指纹与白名单边界

- 开发基准分支：`dot/rust-gpui`（`674cc6e6d8d2af0caf8e1160e64b6d7b10982318`）
- 固定上游：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）
- 前置补丁：`scripts/prepare-meliora-preview.sh` 默认顺序重放 `0001` → `0002` → `0003` → `0004` → `0005` → `0007`（未改动上述补丁或准备脚本）
- 补丁文件：`vendor-patches/meliora/0006-listenfree-local-songs.patch`（2659 行；7 个文件，`+2157 / -124`）
  - Git blob：`30e8587e3fc2492d08bab38b1b0fc45acbc7aea8`
  - SHA-256：`64f8cfd42bf66069fc9310c207eb75e65f5e51e9dad72a85d185eb993f4e0b49`
- PR 修改范围（严格限 Issue #14 PR 白名单）：
  - `vendor-patches/meliora/0006-listenfree-local-songs.patch`
  - `docs/listenfree-local-songs-preview.md`
- 上游改动范围（严格限 Issue #14 上游白名单）：
  - `crates/meliora-ui-core/src/components/table/table_data.rs`：新增 opt-in 类型 `SongRowLayoutMetrics`（含 `time_pad_left`）、`SongRowDisplay`、`SongActionLabels`、`SongNavAction` 与带默认实现的 `TableData` hooks（`default_visible_columns`、`song_row_layout`、`is_song_layout_compact`、`song_action_labels`、`song_empty_label`、`column_header_label`、`is_song_primary_column`、`is_song_album_column`、`is_song_duration_column`、`song_duration_column_width`、`selection_key`、`resolve_song_nav_action`、`should_play_song_on_click`、`song_row_display`、`song_matches_current_track`、`song_play_next`）；不改现有 trait 签名及 `Album`/`Artist` 默认行为；零 `tr!` 调用。
  - `crates/meliora-ui-core/src/components/table/table_item.rs`：保留 `ROW_HEIGHT = 36.0` 与非歌曲表默认渲染路径不变；opt-in 歌曲行实现 `HasLikedState`、复用 `subscribe_liked_updates`/`toggle_like`/`is_song_liked`、观察 `PlaybackInfo::current_track` 与 `selected_id`/`list_focused`（仅状态变化行 `cx.notify()`），提供 `#` 序号（1..=512 缓存）↔ hover 播放按钮、40/34px 圆角 7px 封面与 `MUSIC` 缺图占位、标题/副标题两行省略、预留宽度动作槽（本地禁用的下载/收藏/下一首播放）、专辑/时长列（时长列按 `song_duration_column_width` 绑定持久化 `width` 并保留最小内容下限与 `overflow_hidden`）与可选额外列、10px 行圆角与聚焦边框、单击选中/双击播放、中键下一首、拖拽与右键原菜单。
  - `crates/meliora-ui-core/src/components/table.rs`：保留 `Table::new` 与已有公开方法，新增 `Table::row_count(&self) -> Option<usize>`（零 Vec 克隆）；新增 `default_visible_columns` 初始化拆分（保留 `default_columns` 全部列供菜单切换与旧配置迁移）；新增 `focus_handle`、`selected_id`（稳定曲目 ID）、`list_focused`、`focus_subscriptions`（以 `Rc<RefCell<Vec<Subscription>>>` 保持 `Table` 的 `#[derive(Clone)]`）、`song_layout_compact` 与 `pending_compact`；挂零高度 `canvas` 宽度探测，仅跨越 `<620px` 断点时经 `cx.defer` 切换并 `clear_row_views` + 重置水平滚动；重载行时清理已删除的过期 `selected_id`；表头（时长列与行共用 `song_duration_column_width` 与 `time_pad_left`）、滚动条 top 偏移与 `uniform_list` 外层 `.cached(...h(px(row_height)))` 共享同一 `header_height`/`row_height`；加载完成且为空库时展示居中 `MUSIC` + 空态文案；接入键盘 `Up`/`Down`/`Home`/`End`/`PageUp`/`PageDown`/`Enter`（忽略带修饰键快捷键）与 `ScrollStrategy::Nearest`；**第 3 项阻断修复**：`handle_song_key_down` 的 `ActivateSelected` 分支将 `target_id` 克隆后经 `cx.defer(move |cx| on_select(cx, &target_id))` 延后至当前 `Table` 更新租约释放后再调用，避免 `TrackView` 回调执行 `table.read(cx)` 触发 GPUI 重入 panic（回调仍在新快照中按稳定 ID 核验）。
  - `src/ui/library/listenfree_song_layout.rs`（新增纯逻辑模块，零 `gpui`/`meliora_*` 依赖）：定义与原版 QML 对齐的页面头部与常规/紧凑几何常量（含 `TIME_PADDING_LEFT = 8.0`、`NORMAL_DURATION_COLUMN_WIDTH = 74.0`、`COMPACT_DURATION_MIN_WIDTH = 54.0`）、`is_compact_width`、`compute_song_metrics`、`duration_column_width`、`format_song_subtitle`、`find_track_index_by_id`、`page_step_for_viewport`、`resolve_song_nav_action`、`should_play_on_click` 及 9 项单元测试。
  - `src/ui/library_table.rs`：为 `Track` 实现 opt-in `TableData<TrackColumn>` 歌曲行 hooks；默认可见列设为 `[Title, Album, Length]`，保留 `TrackColumn::all_columns()` 全部 5 列与持久化 `ident`（`"track_number"`/`"title"`/`"album"`/`"artist"`/`"length"`）及原 `get_column` / 排序逻辑；`default_columns()` 中 `TrackColumn::Length` 默认值设为 `NORMAL_DURATION_COLUMN_WIDTH`（`74.0`，对应 `58px` 内容 + `8px` 左/右内边距）；首轮审查修复：`song_row_display` 先生成 `subtitle_normal` / `subtitle_compact` 再移动 `album_raw` 生成 `album`（消除 E0505），零额外克隆；委托 `song_duration_column_width` 到 `listenfree_song_layout::duration_column_width`。
  - `src/ui/library/table_view_header.rs`：对 opt-in 歌曲表观察 `Table` 并在 `row_count()` 变化时缓存格式化 `SONGS_COUNT`，按 `LibraryPage.qml` 渲染 24px 标题与同行 12px 歌曲总数（无重复 tabs、无底线）；其他表格保持原 `view_header` + 列表/网格切换。
  - `src/ui/library/track_view.rs`：保留 `TrackView::new`/`get_scroll_offset` 签名；双击/Enter 回调改为 `listenfree_song_layout::find_track_index_by_id(&items, id.0)` 精确匹配，**移除 `.unwrap_or(0)` 防止陈旧/已删曲目误播第 0 首**；外层容器增加 `28px` 左右页边距及 `min_h(px(0.0))`。
- 模块挂载说明：因 `src/ui/library.rs` 中的 `mod track_view;` 为私有且 `src/ui/library.rs` 不在白名单内，而 `src/ui.rs` 中 `pub mod library_table;` 为公开，故将纯逻辑文件 `src/ui/library/listenfree_song_layout.rs` 通过 `#[path = "library/listenfree_song_layout.rs"] pub(crate) mod listenfree_song_layout;` 在 `src/ui/library_table.rs` 挂载，使 `library_table.rs`、`table_view_header.rs` 与 `track_view.rs` 共用同一模块实例，无重复代码、无越界文件改动。
- 未修改：`src/ui/library.rs`、`src/ui/library/table_shell.rs`、`src/ui/library/view_header.rs`、`src/ui/library/context_menus/track.rs`、`crates/meliora-ui-core/src/components/table/grid_item.rs`、`crates/meliora-ui-core/src/components/table/column_resize_handle.rs`、数据库 schema、`Cargo.toml`、`Cargo.lock`、`translations/`、`0001`–`0005`、`0007`、准备脚本、CI 工作流。
- 依赖与素材许可：未新增依赖或外部素材；所用图标全部来自 Meliora 既有的 Tabler Icons（`DOWNLOAD`、`HEART`、`HEART_FILLED`、`MUSIC`、`PLAY`、`PLAYLIST_ADD`）。

## 2. 原版 ListenFree 歌曲页对照

对照基准：[LibraryPage.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/pages/LibraryPage.qml)、[SongTable.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/SongTable.qml)、[SongRow.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131516214371/music_player_desktop/components/SongRow.qml)（提交 `09e69cfe03520709aa6b131adbda131516214371`）。

| 区域 / 参数 | ListenFree 原版规格 | 本补丁实现 | 差异与说明 |
| --- | --- | --- | --- |
| 页面头部 | 标题 24px Semibold（`x=38, y=18`），同行总数 12px（间距 10px），无重复 tabs | 一致（`TrackView` 左右 `28px` + 头部左右 `10px` = `38px`；`pt=18px, pb=16px`；缓存 `SONGS_COUNT`） | `pb=16px`（而非拉高到 `y=84`）兼顾 800×620 可视行数 |
| 表格边距与表头 | `x=28, width=page-56`；列头高 `34px`；默认三列（歌曲 / 艺术家、专辑、时长）+ `#` | 一致（`HEADER_HEIGHT=34.0`，默认可见 `[Title, Album, Length]`，保留右键列菜单切换 `TrackNumber`/`Artist` 及全部列排序/拖拽重排/调宽） | `column_resize_handle` 维持 36px 高度及全局 `COLUMN_MIN_WIDTH=50px`（不在白名单） |
| 常规行（`>=620px`） | 高 `62px`，圆角 `10px`；`#`/play `38px` + gap `6px` + 封面 `40px`（圆角 `7px`）+ gap `10px`（`titleStart=94px`）→ 标题(14)/歌手(11) → 预留动作槽 `102px` → 专辑(12, `min 115px`) → 时长(11, `58px`, 右对齐) + 右边距 `8px` | 一致（`pl(1px).pr(1px)` 表头对齐行 `border_1`；动作槽始终占位防跳动；时长列默认 `74px` border-box = `58px` 内容 + `8px` 左/右内边距，重排至非末列拖宽并重启后表头与行均跟随保存宽度且不低于 `74px`） | 时长沿用 `format_duration(secs, false)`，≥1h 自动 `h:mm:ss`；向左侧拖到全局 `50px` 时视觉钳制于 `74px`（≤24px 死区） |
| 紧凑行（`<620px`） | 高 `60px`，封面 `34px`（圆角 `7px`）；`#`/play `28px`（`titleStart=78px`），标题 `12px`，副标题合并 `歌手 · 专辑`（有专辑时），动作槽 `84px`，专辑列隐藏，时长 `38px` | 一致（`canvas` 探测表格外层实际宽度，仅跨断点 `cx.defer` 切换并清空行视图缓存、重置水平滚动；时长列最小下限 `54px` = `38px` 内容 + `8px` 左/右内边距，若已保存更宽值如 `180px` 则保持与表头/设置一致，超窄窗由横向滚动兜底） | 其他列与窄窗约束不变；`default_columns` 默认 `74px` 下紧凑窗宽 `420px` 仍为标题留出 `182px` |
| 封面与缺图占位 | 40/34px 圆角 7px；缺封面显示占位 | 复用 `!db://track/{id}/thumb`（70×70 BMP LRU + 表格 200 项 `meliora_cache`），仅视区请求；底层垫 `MUSIC` 图标，缺图透明 1×1 PNG 自然透出占位 | 封面 `img` 自身直接施加 `.rounded(px(7.0))` 与 `ObjectFit::Cover` |
| hover 操作槽 | 下载（本地禁用）/ 收藏 / 下一首播放，槽位预留 | `is_hovered || is_selected` 显示 3 个 `28×28` 圆角 `8px` 按钮（常规图标 18px / 紧凑 16px），非悬停且未选中时不挂载点击热区；本地下载禁用（`opacity 0.3` + tooltip），收藏复用 `toggle_like`，下一首调用 `play_track_next` | 不伪造本地下载功能 |
| 交互与稳定键 | 单击选中、双击/播放图标播放、中键/拖拽/右键菜单、键盘上下/Enter | 单击仅更新 `selected_id` 并聚焦 `Table`；双击或独立 `PLAY` 按钮按当前排序快照播放；保留中键 `handle_middle_mouse`、拖拽 `with_drag_handlers` 与右键 `TrackContextMenu`；`Up`/`Down`/`Home`/`End`/`PageUp`/`PageDown`/`Enter` + 聚焦边框 + `ScrollStrategy::Nearest` | `TrackContextMenu` 原样保留，其上游本身不含“复制”菜单项（文件不在白名单） |

## 3. i18n 键审计

- **仅引用既有键**（无默认文案重复定义）：
  - `src/ui/library_table.rs`：`tr!("UNKNOWN_TRACK")`、`tr!("UNKNOWN_ARTIST")`、`tr!("LIKE")`、`tr!("UNLIKE")`、`tr!("PLAY_NEXT")`
- **新增唯一键**（各仅定义 1 次，未修改 `translations/*.json`）：
  - `src/ui/library_table.rs`：`UNKNOWN_ALBUM`、`SONG_COL_TITLE_ARTIST`、`PLAY_NOW`、`LOCAL_DOWNLOAD_UNAVAILABLE`、`EMPTY_TRACKS_TITLE`
  - `src/ui/library/table_view_header.rs`：`SONGS_COUNT`（`trn!`）
- **`crates/meliora-ui-core`**：新增 `tr!`/`trn!` 数量为 **0**。
- 多行扫描脚本实测（本轮严格 regex 扫描全目录）：`src`（`defs=434, refs=72, missing=0`；全库既有 3 组重复定义 `KUGOU_LIKE_FAILED`、`CREATE_PLAYLIST`、`RELEASED_DATE` 均不在本次修改文件中）；`crates/meliora-ui-core`（`defs=14, refs=1, dups=0, missing=0`）。

## 4. 可复核重放、宿主单测与 Dot 云端核验命令

```sh
bash scripts/prepare-meliora-preview.sh "../meliora local songs r2"
git -C "../meliora local songs r2" apply --check -- "$PWD/vendor-patches/meliora/0006-listenfree-local-songs.patch"
git -C "../meliora local songs r2" apply -- "$PWD/vendor-patches/meliora/0006-listenfree-local-songs.patch"
git -C "../meliora local songs r2" diff --check
git -C "../meliora local songs r2" apply --reverse --check -- "$PWD/vendor-patches/meliora/0006-listenfree-local-songs.patch"

# 独立纯逻辑测试（无需 cargo 或 crates.io）
cat > /tmp/lf_song_layout_host.rs <<EOF
#[path = "$PWD/../meliora local songs r2/src/ui/library/listenfree_song_layout.rs"]
mod listenfree_song_layout;
EOF
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustc --edition=2024 --test -D warnings /tmp/lf_song_layout_host.rs -o /tmp/lf_song_layout_host
/tmp/lf_song_layout_host
```

在有依赖缓存/网络的云端或 Windows 目标机执行：

```sh
# Linux 完整检查、构建与单测
cargo check --locked --no-default-features --bin meliora
cargo build --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu -j4
cargo test --offline --locked --no-default-features -p meliora-ui-core --lib table -j4

# 合成媒体夹具（见 docs/rust-gpui-smoke.md）
python3 scripts/smoke-now-playing.py ../lf-songs-media
# 建议另测：空库冷启、>=300 首合成曲目长 CJK 快速滚动、>=620px 与 <620px 双向断点切换、Length 重排到非末列→拖宽→重启→缩窄紧凑布局、排序后双击/Enter 播放、收藏同步、下一首播放、右键菜单与额外列切换。

# Windows GNU / MSVC 交叉与原生构建
cargo check --locked --no-default-features --bin meliora --target x86_64-pc-windows-msvc
```

## 5. 本轮实际验证结果、指纹与已知限制

- **运行环境**：Ubuntu 24.04.5 LTS x86_64（remote devbox），`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，`rustfmt 1.11.0-stable (0ef1bc3860 2026-11-09)`。
- **审查修订记录（对照 PR #15 审查反馈）**：
  1. `src/ui/library_table.rs::song_row_display`：将 `album` 构造移到 `subtitle_normal` / `subtitle_compact` 之后，避免 `album_raw.as_deref()` 借用期间移动 `Option<SharedString>` 触发 E0505；零额外克隆、不改封面/文本渲染质量。
  2. `TrackColumn::Length` 列宽一致性：在 `SongRowLayoutMetrics` 增加 `time_pad_left`（`8.0`），新增 `TableData::song_duration_column_width`（默认实现 + `listenfree_song_layout::duration_column_width` 委托），`table.rs` 表头与 `table_item.rs` 行单元格均使用 `.w(px(duration_width)).min_w(px(duration_width)).flex_shrink_0()` 与 `time_pad_left`/`right_pad`（行单元格补 `overflow_hidden`）；`default_columns()` 中 `TrackColumn::Length` 设为 `NORMAL_DURATION_COLUMN_WIDTH`（`74.0` = `58 + 8 + 8`），保留常规 `74px` / 紧凑 `54px` 最小下限；其他列与窄窗约束不变。
  3. **第 3 项阻断修复（`Table::handle_song_key_down` 重入 panic）**：`crates/meliora-ui-core/src/components/table.rs` 中 `SongNavAction::ActivateSelected` 分支原在 `Table` 更新租约内同步调用 `on_select(cx, target_id)`，导致 `TrackView` 回调执行 `table.read(cx)` 触发 GPUI 双重租约 panic（`entity_map.rs:164:32`）。现改为克隆 `target_id` 后通过 `cx.defer(move |cx| on_select(cx, &target_id))` 在当前实体更新租约释放后再调用；回调仍在新快照中经 `find_track_index_by_id` 按稳定 ID 核验，绝不回退到下标 0。同时复查 `table_item.rs` 双击与独立播放按钮回调，均挂在 `div.on_click` 而非 `Table` 的 `cx.listener`，不持有 `Table` 更新租约。
- **AGY 本轮已通过**：
  1. 含空格新目录 `prepare-meliora-preview.sh` 默认重放 `0001`/`0002`/`0003`/`0004`/`0005`/`0007` 后，对 `0006` 执行 `git apply --check`、`apply`、`diff --check`、`apply --reverse --check`，全部退出码 `0`；`git status --short` 仅含既定前置文件 + 7 个白名单文件，无越界文件、`Cargo.lock` 未变。
  2. `rustfmt --edition 2024 --check`（重放目录 7 个白名单文件）：通过（`REPLAY_RUSTFMT_OK`）。
  3. 宿主文件编译并运行重放目录的 `src/ui/library/listenfree_song_layout.rs`（`rustc --edition=2024 --test -D warnings`）：**9/9 通过**（0 警告、0 失败，耗时 `0.00s`），覆盖 `LibraryPage.qml` 头部常量、`SongTable.qml`/`SongRow.qml` 常规与紧凑几何（含 `time_pad_left`）、时长列保存宽度与常规 `74px`/紧凑 `54px` 下限钳制（含 `50.0`/`0.0`/`-10.0`/`NaN`/`INFINITY` 与 `180.0` 重排/重启/紧凑一致）、`619.9`/`620.0`/`0`/`NaN`/负宽断点、长 CJK 紧凑副标题合并、重排与已删曲目 ID 不回退 `0`、键盘边界与修饰键忽略、无效视口高度 `PageUp`/`PageDown` 回退、单击/双击与不可用播放门控。
  4. 抽取重放目录 `src/ui/library_table.rs::song_row_display` 中 `album_raw` 实际片段，配非 `Copy` `Arc<str>` 版 `SharedString` 宿主编译运行（`rustc --edition=2024 --test -D warnings`）：**10/10 通过**（含 `album_borrow_and_subtitles_behave_correctly`，0 警告、0 失败）。
  5. 宿主 `RefCell` 租约释放模拟测试（验证克隆 `target_id` 并通过 `defer` 延后调用 `on_select` 后，回调读取 `Table` 不触发借用 panic 且在重排后仍按稳定 ID 定位）：**1/1 通过**（0 警告、0 失败）；同时断言重放目录 `table.rs` 已包含 `cx.defer(move |cx| on_select(cx, &target_id));` 且无同步 `on_select(cx, target_id);`。
  6. i18n 审计（本轮 `r3` 仅在 `table.rs` 改动 3 行非 i18n 代码，沿用 `r2` 扫描结果）：`src`（`defs=434, refs=72, missing=0`，触及文件 0 重复定义；全库 3 组既有上游重复定义未触及）、`crates/meliora-ui-core`（`defs=14, refs=1, dups=0, missing=0`）。
  7. 补丁卫生扫描：`2659` 行，`+2157 / -124`，新增行中 `todo!`、`unimplemented!`、`dbg!`、`println!`、`eprintln!`、`.unwrap()` 命中数为 **0**。
  8. **重放后完整 SHA-256 指纹**（前置文件均与 `docs/rust-gpui-smoke.md` 一致；本轮仅 `table.rs` 变化）：
     - `51412222d41c4e7a3fae1af13a2f4b52ae0729d37b38c7a423405166a0a1993c  crates/meliora-core/src/paths.rs`
     - `5250e21dcfa3f1c0e50ea13c79d9c708bbf3641d66d4a7fc853de943a9874f83  crates/meliora-settings/src/scan.rs`
     - `115e434d75086d9a3f47069f327108515a7a5f60f4666676e869ec708b95833d  crates/meliora-ui-core/src/components/slider.rs`
     - `680787476ec3dd712b011ef8b45dff141f1d4cf711d95228f7215169ba78e15f  crates/meliora-ui-core/src/components/table.rs`
     - `7753b0749565ae89f44e103477528a0ca7d439872670df5855eb87f659358f7f  crates/meliora-ui-core/src/components/table/table_data.rs`
     - `0369ef1aed73feb067f54f007aaccf710f6cd34a33a17ebeebae6d338bee10d3  crates/meliora-ui-core/src/components/table/table_item.rs`
     - `f477289b87adbc550a3bba72df9d2e819f058b0a0b56a4cc8410061e222150be  src/main.rs`
     - `86b380699eda99fc18af1593ba827e763575abb479e7235e3dfa17de49b11f11  src/tray/windows.rs`
     - `9aa3303476e129371dc636bc87522474800c8f5e6483848ca2a391b89b904883  src/ui/app.rs`
     - `dedc444b1f90414625064b01d1512c6b7e5f37dc948e3b5cd93ce1d06b6921d9  src/ui/controls.rs`
     - `f82a070bab56706a0311e3e53b90dc9c869a43bfe5e6c9e99d3bb23a10098ea9  src/ui/controls/info_section.rs`
     - `5bbc715592736a960be4a5b139322416804c0b40911444e3fd847c70a3a3916b  src/ui/immersive.rs`
     - `068ea0e4038641a6088990c5bf1d63fe96591c82af2b294603685f9d1fbbdcb1  src/ui/immersive/listenfree_layout.rs`
     - `f7ace03908672af313dc6bf012e14486a99561ed1331323953715c84d5c11494  src/ui/library/listenfree_song_layout.rs`
     - `b756fbcfdf1cfb0223fd1294877b0ecf149243d3f29d32429311957155a3f85a  src/ui/library/table_view_header.rs`
     - `634ba4611107007e7b4455f071494074214adaf2bb28eb99f287a7998731cf0b  src/ui/library/track_view.rs`
     - `d29573f3734627ad0c31c6ac563877917ce79109844230c5aa0ddf790157b2a3  src/ui/library_table.rs`
     - `da56590d23ee00b5b712238c3812f0e167027af12f1810ac92d4f24ec49a6037  src/ui/lyrics.rs`
     - `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2  Cargo.lock`
- **环境阻塞（如实记录，未通过/未运行）**：
  - 本 VM `curl -sS --max-time 5 -I https://index.crates.io/config.json` 报 `Could not resolve host: index.crates.io`，`/opt/cargo` 无 `registry`/`git` 依赖缓存，因此未执行 `cargo check` / `cargo build` / `cargo test` 及 `Xvfb` GUI/合成 WAV/FLAC 实测。
- **已知限制与未测项**：
  - 本精确新 head 尚未运行完整 Linux / Windows GNU / Windows MSVC 构建、翻译生成器实跑与 `Xvfb` GUI 回归（含鼠标单击与 Enter、键盘移动、排序/刷新后稳定身份、双击与独立播放按钮、空库、长 CJK、数百首快速滚动、双向断点切换、`Length` 重排→拖宽→重启→紧凑布局、收藏、下一首、队列与右键菜单）。Dot 此前在隔离诊断副本上验证了同样的 `cx.defer` 修复，但不代替本精确新 head 的独立构建与复测。
  - `column_resize_handle`（不在白名单）使用全局 `COLUMN_MIN_WIDTH = 50.0`：若将非末列 `Length` 向左拖至 `50.0`–`73.9`，表头和行按最小内容下限视觉钳制于 `74px`（常规）/ `54px`（紧凑），从而存在最多 `24px`（常规）/ `4px`（紧凑）的左拖死区。
  - 首次渲染在容器宽 `<620px` 时，`Table::new` 以 `compact=false` 起步，首帧 `canvas` 探测到真实宽度后经 `cx.defer` 切换一次至 `compact=true`（不产生持续重绘）。
  - `TrackContextMenu` 原样保留（上游未内置“复制”菜单项）；在线音源下载、侧栏重排、搜索过滤页、滚动位置持久化与液态玻璃材质属其他模块，不在本补丁范围。
  - 若 `column_resize_handle` 后续需精确 34px 高度或按列下限可由 Dot 另行微调（当前文件不在白名单）。
  - Windows 实机启动、WASAPI 音频、100%/125%/150% DPI、2560×1600 / 165Hz 帧时间、GPU/CPU/内存/功耗与分发许可放行门均**未测**。


> [DOT] 2026-12-22：精确修订已通过 Dot 独立 Linux 实际 515 曲库回归、9/9 逻辑测试、完整 Windows GNU x64 交叉链接，合入 `3b5aba3d7d4cbed5feeb06252567b964f271b9ab`。详见 [独立验收](rust-gpui-smoke.md)。Windows 实机未执行。
