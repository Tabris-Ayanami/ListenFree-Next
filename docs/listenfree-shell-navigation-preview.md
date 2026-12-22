# ListenFree 主界面侧栏、顶栏与简体中文导航（补丁 0015）

基于固定上游 [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4)（`d536f5d405ef69b8b800bfb32e76700fbb10d9e4`）与 `dot/rust-gpui`（基线 `0cf61f07614b101e2a73aef14ccd86bfd4c07a7f`）默认重放的 `0001`–`0008`、`0010`–`0012` 补丁，新增独立增量补丁 [`vendor-patches/meliora/0015-listenfree-shell-navigation.patch`](../vendor-patches/meliora/0015-listenfree-shell-navigation.patch)。

UI 布局与交互顺序严格参照旧版 [AppShell.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/AppShell.qml)、[AppTheme.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/AppTheme.qml)、[WindowTrafficButton.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/WindowTrafficButton.qml) 及 [产品说明](product.md)。Apple Music 仅作材质与运动参考；本补丁不涉及共享 GPU shader、统一玻璃材质或 `AppShell` 队列浮层。

## 1. 白名单与指纹

- **仓库变更文件（2 个）**：
  - `vendor-patches/meliora/0015-listenfree-shell-navigation.patch`（`2326` 行，`+1444 / -422`，Git blob `5c89cbce90783186a1ae88d349164b7e24cf6f96`，SHA-256 `6f38624f91a53386ec1d08797e8c17a92c9d01fbacc181fda3d7d30a0c6ec395`）
  - `docs/listenfree-shell-navigation-preview.md`
- **上游触及文件（5 个，与 `0001`–`0008`、`0010`–`0012` 及 PR #22 草案 `0013`–`0014` 零重叠）**：
  - `src/ui/library/sidebar.rs`（SHA-256 `0c7e4f084c67a0af00c3c9402b8e3dd4e41dc3e66a2d50e688ea00dbf9a58519`）
  - `src/ui/library/sidebar/playlists.rs`（SHA-256 `cbdced3f6db5e15662ab0168aa80eedfe1808b53417967387330c5ac4a53855d`）
  - `src/ui/library/sidebar/listenfree_navigation.rs`（新增，纯 Rust 无 `gpui`/`meliora_*`/`cntp_i18n` 依赖；SHA-256 `03d7b9f43d15da5bc9be26c57a74d9ae3bb8a3708f6ef3df13948a7ec2d9e10c`）
  - `src/ui/header.rs`（SHA-256 `c60dd37aeb5940cf09ad180c168cc745206d664d8453d07a4ab5fdae61d85b84`）
  - `translations/zh-CN.json`（SHA-256 `d7f968906a064ef0bc198b64a4962e97b36c2839ef5b0a9e63eaa3cebfa38be6`）
- **未修改**：`app.rs`、`controls`、`queue`、`immersive`、`lyrics`、`library/track_view`、`crates/meliora-ui-core`、全局主题/GPU、`Cargo.toml`/`Cargo.lock`（SHA-256 仍为 `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2`）、`translations/en.json`、`translations/meta.json`、其他语言翻译、既有补丁及音频/网络核心。
- **保留公开接口**：`Sidebar::new(cx, nav_model)`、`Header::new(cx)`、`NavButtons`、`nav_buttons()`、`ScanStatus::new(cx)`、`search_bar(cx)` 及各自 `Render`/`RenderOnce` 实现签名不变。

## 2. 品牌资产核查结论

- 检查旧仓 `music_player_desktop/assets/freeListen_wordmark.svg`：内容为 `<text ... font-family="cursive">FreeListen</text>`（仍为旧名 `FreeListen` 且依赖通用 cursive 字体），且旧仓根目录 `LICENSE` 返回 404 未见明确许可文件。
- 按任务要求，**未复用** `freeListen_wordmark.svg`，亦未复制任何外部图片、图标或商业字体；顶栏品牌位置（及 macOS 侧栏顶部）使用清晰的 `ListenFree` 原生文本标识，不再显示 `Meliora` 字样或原 logo。

## 3. 实现对照

| 区域 | 参照要求 | 本补丁实现 |
| --- | --- | --- |
| 侧栏尺寸与折叠动效 | `216px` 展开、`76px` 折叠、`12px` 内容边距、平滑折叠/展开、结束停绘 | 在 `listenfree_navigation.rs` 固化 `SIDEBAR_EXPANDED_WIDTH=216`、`SIDEBAR_COLLAPSED_WIDTH=76`、`SIDEBAR_CONTENT_MARGIN=12`、`SIDEBAR_ITEM_HEIGHT=42`、`SIDEBAR_ITEM_RADIUS=12`、`SIDEBAR_ITEM_GAP=6`、`SIDEBAR_ICON_SIZE=20`；`Sidebar::new` 仅在存储值仍为上游默认 `225px`（或非法值）时归一到 `216px`，保留用户手动拖拽宽度；`WidthTween` 采用 `220ms` `ease_in_out_cubic` 并在中途反向时按剩余距离缩放时长，`reduced_motion_enabled(cx)` 下立即贴合；动画到达终点后清空 `width_tween` 且不再调用 `request_animation_frame()`。 |
| 侧栏一级导航顺序 | 发现 / 歌单 / 电台 / 歌曲 / 专辑 / 艺术家 / 我的收藏 | 通过 `PRIMARY_NAV_ORDER` 严格固定 7 项顺序；默认 `--no-default-features` 下仅对真实 `ViewSwitchMessage` 路由开放点击：`歌曲 -> Tracks`、`专辑 -> Albums`（含 `Release`）、`艺术家 -> Artists`（含 `Artist`）、`我的收藏 -> Playlist(liked_playlist_id)`（读 `PlaylistList::liked_playlist_id()`，加载前默认回落 `LIKED_SONGS_PLAYLIST_ID`）。`发现`/`歌单`/`电台` 在无 `kugou` 特性下显式禁用（`opacity 0.48`、`cursor_default`、无 `on_click`、附 tooltip 说明依赖在线音源 `#16`），不伪造页面或数据；`#[cfg(feature = "kugou")]` 下复用既有 `KugouRanks`、`KugouPlaylists` 与底部 `kugou_pill`，不损失已有功能。 |
| 辅助列表与既有歌单 | 保留 `Files` 与真实自建歌单，不妨碍一级顺序 | 在 7 项主导航下方增加 `AppShell.qml` 风格的 `SectionLabel`（展开显示 `列表`，折叠居中 `30×2px` 短横条），其下依次放置 `文件`（`ViewSwitchMessage::Files`）与既有 `PlaylistList`（保留全部真实 SQLite 歌单、`新建歌单`、拖拽排序/投递、右键重命名/导出/确认删除及 `PLAYLIST_SIDEBAR_ITEM_HEIGHT` 高度计算）。折叠态通过 `.flex().flex_col().items_center()` 与展开态 `.w_full()` 使图标严格居中于 `x=38px` 轴线，并保留 `deferred` 悬浮标签。 |
| 顶栏框架与背景一致 | `58px` 高、与全局画布背景一致、左侧品牌折叠入口 | `Header::render` 按 `TOOLBAR_HEIGHT=58`、`bg(theme.background_primary)` 渲染（与 `window_chrome.rs` 全局背景一致，移除原 `37px` + `background_secondary` + 底边框，避免重复全屏绘制）。非 macOS 下左侧同宽（`animated_sidebar_width`）延伸块承载 `header-sidebar-toggle`（展开显示折叠图标 + `ListenFree`，折叠仅居中图标，点击翻转 `Models::sidebar_collapsed` 并与侧栏同步动画）；macOS 保留 `72px` 系统红绿灯占位并将折叠入口放在 `Sidebar` 顶部。保留 `WindowControlArea::Drag`、非 Windows 拖拽移动/双击最大化及 `Decorations::Client` 圆角。 |
| 顶栏控件与窗口动作 | 复用后退/前进、搜索、主题/设置、窗口动作，不新增假按钮 | 后退/前进（保留两枚 `32×32` 圆形按钮与禁用态）、响应式 `search_bar_sized`（`800px`–`2560px` 无重叠，`>=188px` 显示 `Ctrl+F`，继续派发 `Search` action，保留 `pub fn search_bar(cx)`）、扫描状态（文案改为 ListenFree）、由原侧栏底部迁移至顶栏右侧的圆形主题切换（`MOON`/`SUN`，`Header` 新增 `Settings` 观察保证图标即时刷新）与设置按钮（`SETTINGS`）、ListenFree 顺序窗口圆钮（最小化 `#2fc866` → 最大化/还原 `#ffbf18` → 关闭 `#ff5f57`，悬停显示图标，挂载 `WindowControlArea::Min/Max/Close` 并经 `meliora_ui_core::request_tray_close` 保持托盘/退出决策）。未新增假下载或假歌词。 |
| 窄窗与防误触 | 不溢出、不与拖拽冲突 | 顶栏内全部交互控件挂载 `.occlude()` 与 `swallow_titlebar_drag`（`on_mouse_down` 阻止冒泡至标题栏拖拽），搜索框使用 `.flex_shrink(1.0)` 与 `.truncate()`；`800px` 最小窗宽展开态计算宽度 `>=188px`、无重叠。外层 `nav_group` 独立持有 `gap(px(6.0))`，避开 `meliora-ui-core` `sidebar()` 内部硬编码 `gap(px(2.0))` 覆盖。 |

## 4. 简体中文翻译与 i18n 审计

仅修改 `translations/zh-CN.json`（UTF-8 / LF / 2 空格缩进 / 末尾换行，未改 `en.json`、`meta.json` 或其他语言，未改默认语言设置）：

- **补齐既有补丁（`0002`/`0003`/`0006`/`0008`）缺失的 19 个键**：
  `CLASSIC_GO_TO_ALBUM`、`CLASSIC_KINETIC_STAGE`、`CLASSIC_MEDIA_INFO`、`CLASSIC_ONLINE_STREAM`、`CLASSIC_SHOW_IN_FOLDER`、`CLASSIC_STAGE_MODE`、`COLLAPSE_PLAYER`、`EMPTY_TRACKS_TITLE`、`EXPAND_PLAYER`、`LIKE_UNAVAILABLE`、`LOCAL_DOWNLOAD_UNAVAILABLE`、`MORE_CONTROLS`、`NO_TRACK`、`PLAY_NOW`、`QUEUE_DURATION_LOADING_TOOLTIP`、`QUEUE_LOCATE_CURRENT`、`SONGS_COUNT`（plural `{"other": "{{count}} 首歌曲"}`）、`SONG_COL_TITLE_ARTIST`、`UNKNOWN_ALBUM`。
- **新增 11 个唯一键（每个 `tr!` 默认值全仓仅定义 1 次，`NAV_DISCOVER`/`NAV_PLAYLISTS` 已提升到 `#[cfg]` 分支外避免双定义）**：
  `NAV_DISCOVER`、`NAV_MY_FAVORITES`、`NAV_PLAYLISTS`、`NAV_RADIO`、`NAV_UNAVAILABLE_DISCOVER`、`NAV_UNAVAILABLE_PLAYLISTS`、`NAV_UNAVAILABLE_RADIO`、`SIDEBAR_LIST_SECTION`、`WINDOW_MAXIMIZE`、`WINDOW_MINIMIZE`、`WINDOW_RESTORE`。
- **对齐 6 个既有导航/队列/顶栏提示文案**：
  `ARTISTS`（`艺人` → `艺术家`）、`TRACKS`（`曲目` → `歌曲`）、`CLEAR_QUEUE`（`清空` → `清空列表`）、`SCAN_WATCHING_TOOLTIP_BODY`（`Meliora` → `ListenFree`，同步更新 `header.rs` 默认串）、`SEARCH_PLACEHOLDER`（`搜索歌曲、艺术家或歌词`）、`SIDEBAR_PLAYLISTS`（`播放列表` → `歌单`）。
- **保留上游归属文案**：`ABOUT`、`ABOUT_COPYRIGHT`、`ABOUT_SECTION_ABOUT_SUBTEXT`、`UPDATE_*`、`APP_NAME`、`HIDE`、`QUIT` 等全局品牌/更新文案不在本任务范围，保持原状以免破坏 `en`/`zh-CN` 归属一致性。
- **全仓正则审计结果（重放后）**：
  `I18N_TOTAL_KEYS=464`、`ZH_KEYS=480`、`MISSING_IN_ZH=0`、`TOUCHED_DUPS=0`、`TOUCHED_REFS_MISSING=0`、`PH_MISMATCH=0`（既有 5 组跨 crate 重复键位于未触及文件 `controls.rs`/`playback_controls.rs`/`track.rs`/`kugou_playlists.rs`/`import.rs`）。JSON 语法及重复键检查通过。
  - 注：`SIDEBAR_LIBRARY` 与 `SIDEBAR_PLAYLISTS` 不再由 `sidebar.rs` 定义，`cargo check` / `build.rs` 重跑 `cntp_i18n_gen` 时会自动同步 `en.json` 与 `meta.json`。

## 5. 环境与验证结果

### 5.1 宿主环境（已执行）

- **环境**：Ubuntu 24.04.5 LTS x86_64（内核 `6.18.65`）、`rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0 (3acc79c0c 2026-11-05)`、`rustfmt 1.11.0-stable (0ef1bc3860 2026-11-09)`、`Python 3.12.16`。
- **通过项**：
  1. 含空格全新目录重放 `scripts/prepare-meliora-preview.sh`（`0001`–`0008`、`0010`–`0012`）+ `0015`：`git apply --check` / `git apply` / `git diff --check` / `git apply --reverse --check` 全部通过（`REPLAY_APPLY_DIFF_REVERSE_OK`）。
  2. 4 个触及 Rust 文件 `rustfmt --edition 2024 --check`（在 `/tmp` 下执行以避开 `rust-toolchain.toml` 解析）：通过（`REPLAY_RUSTFMT_OK`）。
  3. 独立纯逻辑单测 `rustc --edition=2024 --test -D warnings "$REPLAY/src/ui/library/sidebar/listenfree_navigation.rs"`：**8/8 通过**（0 警告、0 失败，`0.00s`），覆盖 7 项导航顺序、默认/`kugou` 启用矩阵、`225→216` 默认归一与自定义宽保留、折叠/展开/非法值目标宽、反向补间时长缩放与减弱动效归零、`InOutCubic` 收敛停止、`76px` 图标/分隔条 `x=38px` 居中与文字透明度渐变、`800px`–`2560px` 顶栏搜索框无重叠。
  4. 补丁白名单严格校验（仅 5 文件）：**`WHITELIST_OK`**。
  5. 新增行卫生扫描（`todo!`、`unimplemented!`、`dbg!`、`println!`、`eprintln!`、`.unwrap()`）：**`HYGIENE_HITS=0`**。
  6. 全仓 `tr!`/`trn!` 与 `translations/zh-CN.json` 审计（含重复键、缺失键、占位符匹配、LF/末尾换行）：**`I18N_AUDIT_OK`**。
  7. 人工 API 核查：已确认 `flex_shrink(1.0)`、`shadow_sm`、`shadow_md`、`whitespace_nowrap`、`cursor_default`、`rounded_tl`/`rounded_tr`、`window_control_area`、`meliora_ui_core::request_tray_close`、`use_keyed_state`、`SettingsGlobal`、`LIGHT_THEME_ID`、`LIKED_SONGS_PLAYLIST_ID` 与上游源码一致（修复了初稿误用的 `flex_shrink_1()`、`NavButton::rounded_full` 覆盖及 `sidebar()` 强制 `gap(2.0)`）。

### 5.2 复现命令（宿主可运行部分）

```bash
REPLAY="/tmp/meliora replay check 0015"
rm -rf "$REPLAY"
bash scripts/prepare-meliora-preview.sh "$REPLAY"
git -C "$REPLAY" apply --check -- "$PWD/vendor-patches/meliora/0015-listenfree-shell-navigation.patch"
git -C "$REPLAY" apply -- "$PWD/vendor-patches/meliora/0015-listenfree-shell-navigation.patch"
git -C "$REPLAY" diff --check
git -C "$REPLAY" apply --reverse --check -- "$PWD/vendor-patches/meliora/0015-listenfree-shell-navigation.patch"
(cd /tmp && rustfmt --edition 2024 --check \
  "$REPLAY/src/ui/library/sidebar/listenfree_navigation.rs" \
  "$REPLAY/src/ui/library/sidebar.rs" \
  "$REPLAY/src/ui/library/sidebar/playlists.rs" \
  "$REPLAY/src/ui/header.rs")
rustc --edition=2024 --test -D warnings "$REPLAY/src/ui/library/sidebar/listenfree_navigation.rs" -o /tmp/test_nav_replay && /tmp/test_nav_replay
```

## 6. 未测项与后续需 Dot 处理的跨文件需求

### 6.1 未测项（Linux / Windows 分列）

- **Linux（当前 VM 无 crates.io 依赖缓存，仅 `/opt/cargo/bin`，无 `~/.cargo` 且无法访问 `crates.io`）**：
  - `cargo check --locked --no-default-features --bin meliora`：**未测**
  - `cargo check --locked --features kugou --bin meliora`：**未测**
  - root tests（`cargo test --locked --offline --no-default-features --bin meliora`）：**未测**
  - 真实 GPUI 界面截图与合成 FLAC 3 首 / 512 首交互回归（切换歌曲/专辑/艺术家/我的收藏/真实歌单/文件、搜索、主题、设置、窗口操作、216/76px 折叠展开、缩放/恢复、窄→宽、亮暗、简中/英文、不误触队列/播放/详情）：**未测**
- **Windows x64**：
  - Windows GNU / MSVC 编译链接、启动、窗口圆角/原生 `WindowControlArea` 命中与系统按钮交互、托盘隐藏/退出、WASAPI 播放、100%/125%/150% DPI、2560×1600 / 165Hz 帧时间、内存/能耗及第三方许可门：**全部未测**。

### 6.2 需 Dot 后续评估/集成的跨文件项（均在白名单外）

1. **顶栏当前歌词订阅**：`Header` 未订阅歌词行状态，为避免在未设计前引入热路径重绘，暂不渲染顶部居中歌词（保持干净留白）。
2. **`AppShell` 浮层队列与统一玻璃材质**：队列 `58px` 顶边 / `390px` / 详情 `<=520px` 浮层及背景采样折射留待 Dot 在 `app.rs` 与共享渲染层集成（本补丁已将顶栏高度对齐至 `58px`）。
3. **全局常量与品牌收口**：`crates/meliora-ui-core/src/storage_data.rs` 中 `DEFAULT_SIDEBAR_WIDTH` 仍为 `225px`、`constants.rs` 中 `COLLAPSED_SIDEBAR_WIDTH` 仍为 `52px`；`APP_NAME`/托盘/关于/更新器中仍保留上游 `Meliora` 命名与归属。
4. **专属图标与在线入口**：当前 `assets/icons/` 无独立 `radio.svg` 与 `compass.svg`，暂复用已打包的 `MICROPHONE` 与 `WORLD`；`发现`/`歌单`/`电台` 待 `#16` 接入后放开真实路由。
5. **键盘焦点增强**：现有 `Ctrl+F`、后退/前进与点击/悬浮提示已保留；如需完整方向键侧栏漫游与焦点环视觉 token，建议在共享组件层统一设计。
