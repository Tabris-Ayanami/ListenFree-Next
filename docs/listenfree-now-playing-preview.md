# ListenFree 播放详情经典页预览补丁（Meliora `0003`）

> **状态声明**：本补丁（`vendor-patches/meliora/0003-listenfree-now-playing.patch`）仅改动隔离预览源码的 3 个 UI 白名单路径（含新增同目录纯逻辑模块 `src/ui/immersive/listenfree_layout.rs`），基于最新 `dot/rust-gpui`（`dc6c51038f6f5399fd68f8035dd442f93444d8c2`）及默认准备脚本顺序重放的 `0001` + `0002` + `0004`。已针对 Dot 首轮审核（`6463ced425fd812fa09a1476e71dbbb2f6759342`）完成全部 4 项代码修订与宿主测试命令修正。本远程 VM 因无法解析 `index.crates.io` 且 `/opt/cargo` 无 `gpui-ce` 离线缓存，**仍未完成全应用 `cargo check` / 链接 / Xvfb 交互回归**；请 Dot 在云端复跑完整编译、交互回归及 Windows 交叉链接。**Windows 实机、MSVC 构建、长 CJK 正式截图、DPI、165Hz 帧时间、内存、功耗与依赖分发许可门仍为未测/未完成**。

## 1. 基线、指纹与白名单边界

- 开发基准分支：`dot/rust-gpui`（`dc6c51038f6f5399fd68f8035dd442f93444d8c2`）
- 固定上游：Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9）
- 前置补丁：`scripts/prepare-meliora-preview.sh` 默认顺序重放 `0001` + `0002` + `0004`（未改动 `0001`、`0002`、`0004` 或准备脚本）
- 补丁文件：`vendor-patches/meliora/0003-listenfree-now-playing.patch`（3691 行）
  - Git blob：`c5d3c117d621322e0d27bf4b7306ba1f85cd5d86`
  - SHA-256：`1178f21be326673537c24c1a2108bafc89404657d10c40a7db2098bf11bebeff`
- 补丁修改范围（严格限 Issue #12 白名单）：
  - `src/ui/immersive.rs`（默认舞台改为 `ImmersiveStageMode::Classic`；新增 `ClassicProgressView`、`ClassicLyricsView`、`render_classic_stage`、`render_media_info_popover`、`render_stage_header_controls`；接入 `0004` 滑杆策略与 `track_epoch` 守卫；封面图圆角直接施加于 `managed_image`；补齐 `gpui::{Div, Stateful}` 并消除 23 处重复 `tr!` 默认定义；完整保留 `PosterWall` 与 `KineticLyrics`）
  - `src/ui/lyrics.rs`（23 行变更，与首轮完全一致：暴露 `Lyrics::content_text()`；`reset_track_state()` 同步清空 `parsed`/`content`、重置 `list_state` 并自增 `parsed_generation`；异步加载未命中缓存时立即 `cx.notify()` 防串旧曲；`parse_lyrics()` 移除 `lrc::interpolate_missing_words()` 调用，不再伪造缺失的逐字时间）
  - `src/ui/immersive/listenfree_layout.rs`（新增纯逻辑模块，零 `gpui`/`meliora_*` 依赖，含经典双栏几何计算、时间/副标题格式化、播放模式循环、进度与基于逐字进度差值的歌词重绘门控、离散字号档位、滚动目标钳位及 9 项单元测试）
- 未修改：`src/ui/app.rs`、`src/ui/controls.rs`、`src/ui/controls/info_section.rs`、`crates/meliora-ui-core/src/components/slider.rs`、`src/ui/lyrics/lrc.rs`、`src/ui/lyrics/krc.rs`、`Cargo.toml`、`Cargo.lock`、`assets/`、`translations/`、CI 工作流、`0001` / `0002` / `0004` 补丁。
- 保留既有公开接口：`ImmersiveView::new(cx, lyrics: Entity<Lyrics>)`、`Models::immersive`、`set_immersive`、`ImmersiveStageMode::{PosterWall, KineticLyrics}`、`Lyrics::parsed_lines`、`Lyrics::parsed_generation`、`parse_lyrics`、`word_progress`、`lerp_color`。
- 依赖与素材许可：未新增依赖、未复制第三方页面资产；所用图标全部来自 Meliora 已随附的 Tabler Icons（见上游 `assets/icons/LICENSE`）。

### 首轮审核修订汇总（对应 `6463ced` → 当前提交）

1. **编译 import 与 23 处重复 `tr!` 定义**：
   - 在 `src/ui/immersive.rs` 补充 `gpui::{Div, Stateful}`（修复 `classic_round_button` 返回类型 `E0425`）。
   - 移除不再使用的 `SLIDER_CHANGE_INTERVAL` import（`src/ui/immersive.rs` / `src/ui/lyrics.rs` 中均已无 `.change_interval(` 或 `SLIDER_CHANGE_INTERVAL` 残留）。
   - 18 个已在其它根 crate 文件定义的既有键（`NO_LYRICS`、`NO_TRACK`、`UNKNOWN_TRACK`、`UNKNOWN_ARTIST`、`LIKE_UNAVAILABLE`、`UNLIKE`、`LIKE`、`SHUFFLE`、`REPEAT_OFF`、`REPEAT`、`REPEAT_ONE`、`PREVIOUS_TRACK`、`PAUSE`、`PLAY`、`NEXT_TRACK`、`EQUALIZER`、`UNMUTE`、`MUTE`）全部改为仅 key 的 `tr!("KEY")`。
   - 4 个 `immersive.rs` 内部重复定义键各保留 1 处默认文本（`CLASSIC_MEDIA_INFO` 保留弹层标题、`IMMERSIVE_EXIT` 保留经典右上收回、`CLASSIC_KINETIC_STAGE` 保留经典右下切换、`IMMERSIVE_BACK_TO_POSTER_WALL` 保留上游 `console-poster-wall-btn` 原行），其余改为 `tr!("KEY")`。
   - 全量多行扫描 `tr!` 与 `tr_noop!`：涉及白名单 3 文件的重复定义数 **0**，31 个 `immersive.rs` 引用键在根 `src/` 中缺失定义数 **0**（剩余 5 处均为上游既有的 `crates/` 与 `src/` 成员间键，未改动）。
2. **复用 `0004` 共享滑杆策略（未改共享组件或浮岛）**：
   - `ClassicProgressView`（`classic-np-progress`）：新增 `track_epoch: u64` 与 `info.current_track` 观察者（切换曲目自增，可见时通知）；使用 `.id(("classic-np-progress", track_epoch))` 与 `.commit_on_release()`，并在 `on_change` 中通过 `progress_view.read_with(cx, |this, _| this.track_epoch == track_epoch)` 校验世代后才调用 `seek_to_fraction`。
   - `KineticLyrics` 底部进度（`stage-floating-slider`）：在 `ImmersiveView` 新增 `track_epoch: u64` 并在 `info.current_track` 观察者无条件自增；同样切换为 `.id(("stage-floating-slider", track_epoch))`、`.commit_on_release()` 与弱引用 `track_epoch` 校验。
   - `classic-np-volume-slider` 与 `console-vol-slider`：切换为 `.live_change()`（仅指针值变化时即时提交，无定时器或空闲轮询）。
3. **逐字歌词收尾重绘谓词**：
   - 在 `src/ui/immersive/listenfree_layout.rs` 新增零分配 `word_progress_value`（与 `src/ui/lyrics.rs::word_progress` 同式）及 `any_word_progress_changed_by`。
   - `should_notify_classic_lyrics(prev_line, next_line, has_real_words, word_progress_changed)`：切行必重绘；普通 LRC 行内始终静默；真实逐字行在当前行任一词的前后 `word_progress` 发生变化时重绘（含末字收尾进入间奏如合成夹具第一行 `3950→4000ms`、播放或暂停时前/后跨越字边界、零时长词跨过 `start_ms`），进入间奏并完成后（如 `4000→4250ms`、`4100→5900ms`）与字间空隙完全停绘。
   - `ClassicLyricsView` 的 `info.position` 观察者记录 `prev_pos_ms` 并直接调用 `any_word_progress_changed_by(&line.words, prev_pos_ms, pos_ms, |w| (w.time_ms, w.duration_ms))`。
4. **封面圆角裁切**：
   - `ManagedImage::paint` 直接将自身 `self.style.corner_radii` 传入 `window.paint_image(...)`，仅在外层 `div` 设 `rounded` + `overflow_hidden` 会漏出方角。
   - 已在 `classic-np-art` 的内层包装 `div` 与 `managed_image(...)` 本身均施加 `.rounded(px((layout.cover_corner_radius - 1.0).max(0.0)))`（扣除 `border_1()` 1px 边框，避免方角外露与边缘缝隙）。
5. **独立逻辑测试复现命令**：
   - 修正模块头注释与本文第 5 节命令为宿主文件 `#[path = ".../listenfree_layout.rs"] mod listenfree_layout;`（原直接 `rustc --test listenfree_layout.rs` 因 `pub(super)` 报 `E0433`）。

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
| 左栏封面 | 方形、`cornerRadius: 20`、单击收回 | 一致（外框 `rounded(20)` + `border_1` + 内层与 `managed_image.thumb_max(512)` 均设 `rounded(19)` + 底部 `MUSIC` 占位 + 单击 `set_immersive(false, cx)`） | 720ms 浮岛封面单击可反向连续展开须由 Dot 后续打通跨组件容器 |
| 标题与操作区 | `y = cover + 20*s`、`width = cover + 12`；左 `标题`（`22*s` Bold）+ `歌手 / 专辑`（`12*s`）；右 `收藏` + `媒体信息/下载` | 一致（左单行省略 + 完整 tooltip；右 `HEART/HEART_FILLED` 真实 DB/在线收藏 + `DISC` 真实媒体信息弹层） | 无在线下载后端，不放假下载按钮；本地曲目弹层支持「前往专辑」「在文件夹中显示」；在线流仅显示「Online stream」不暴露原始签名 URL |
| 进度与时间 | 4px 轨（16×s 热区）+ 左 `mm:ss` / 右 `-mm:ss` | 一致（`ClassicProgressView` 独立实体，播放态 `250ms` 量子刷新，`.commit_on_release()` 按住仅预览、松手一次提交，含 `track_epoch` 世代守卫，≥1h 自动 `h:mm:ss`） | 沿用 `slider()` 悬停时间预览与 `seek_to_fraction` 守卫；无直播后端/波形 |
| 走带行顺序 | **模式(40) → 上首(48) → 播放/暂停(64) → 下首(48) → 音效(40)**，间距 `10*s` | 顺序与直径比例完全一致 | 模式左键循环（列表循环/单曲循环/随机/关闭，尊重 `always_repeat`），右键保留 `StopAfterCurrent`；tooltip 明确注明后端尚无无尽模式，未伪造空按钮；音效派发真实 `OpenEqualizer` |
| 音量行 | 静音图标 + 水平滑杆 + 百分比 | 一致（`volume_toggle_target` 真实静音切换 + `.live_change()` 即时提交滑杆 + 整数缓存百分比标签，标签槽宽 `>= 28px` 防 `100%` 截断） | — |
| 右栏歌词 | `x = contentLeft + leftCol + gap * 0.82`，`y = max(42, topInset * 0.55)`，`width = w - x - 54` | 坐标公式完全一致 | 共享 `Lyrics` 实体 + 虚拟化 `gpui::list` + `floating_scrollbar` + 垂直居中锚点 `0.50`；当前默认左对齐，字号/对齐/译文开关与评论翻页留待设置接口接入 |
| 顶部/底部入口 | 右上收回（`CHEVRON_DOWN`）；左下队列（`x=32, y=h-50`）；右下舞台/辅助列（`right=12, bottom=18`） | 位置与图标一致 | 左下队列按钮置 `show_queue=true, show_lyrics=false` 并退出沉浸显示真实队列侧栏；右下保留切换至 Meliora `PosterWall`（`GRID`）和 `KineticLyrics`（`LYRICS`），两非经典舞台右上保留返回 `Classic` 与退出按钮 |
| 背景材质 | 全窗模糊封面/动态流转 + `Overflow` 满溢可选 | 复用 Meliora 既有 `backdrop_sharp_fill`（400ms crossfade + `reduced_motion` 硬切）+ 平衡渐变暗幕 | 兼容纯白/纯黑/高饱和封面可读性；模糊/动态背景、液态玻璃与 `Overflow` 满溢风格留待后续专项 |

## 3. 关键状态、长 CJK 标题与歌词语义核查

| 场景 | 实现行为 |
| --- | --- |
| 无曲（`PlaybackState::Stopped` 或 `current_track == None`） | 不再借用 `queue.position == 0` 队头封面；封面区显示 `MUSIC` 占位；标题显示 `NO_TRACK`（引用既有默认定义 `"Nothing playing"`），副标题显示 `APP_NAME`；收藏与媒体信息置灰禁用；进度 `0.0`、`00:00 / -00:00`（`seek_to_fraction` 拦截空定位）；歌词区显示 `NO_LYRICS` |
| 暂停 / 播放与拖动 | 中间按钮切换 `PLAY` / `PAUSE`；进度条按住仅预览、松手校验 `track_epoch` 后一次 `seek_to_fraction`；音量滑杆 `.live_change()` 指针变化即提交、静止无轮询 |
| 封面有 / 无与圆角 | `managed_image` 底层始终垫 `MUSIC` 占位图标；真实图像本身及内层容器均设 `rounded(19)` 贴合外框 `rounded(20)` + `border_1`；停止态清空背景槽 |
| 长 CJK 标题与歌手/专辑 | 标题与副标题均设 `min_w(0)` + `overflow_x_hidden` + `text_ellipsis` + hover 完整 tooltip，不挤压右侧收藏/媒体信息按钮（Dot 首轮实测 1100×710 与 800×620 均可用） |
| 逐字 vs 普通 LRC vs 纯文本歌词 | `src/ui/lyrics.rs::parse_lyrics()` 不再调用 `lrc::interpolate_missing_words()`；普通 LRC `words` 为空，仅在行切换时整行强调并滚动；KRC 等真实含字时间标签的行保留 `words` 并在**当前活动行**逐字扫色，基于前后 `word_progress` 差值触发末字收尾与跨越字边界的重绘，间奏内完全停绘；无时间轴纯文本走 `Lyrics::content_text()` 可滚动呈现；无歌词显示 `MICROPHONE` + `NO_LYRICS` |
| 切歌不串旧曲 | `Lyrics::reset_track_state()` 同步清空 `parsed`/`content`、重置 `list_state` 并自增 `parsed_generation`；异步加载未命中缓存时立即 `cx.notify()`。`ClassicLyricsView` 另监听 `current_track` 路径变更立刻清空镜像；`ClassicProgressView` 与 `ImmersiveView` 均维护 `track_epoch` 防止切歌途中松手误定位新曲 |
| 快捷键与既有舞台 | 根节点保留 `.key_context("Immersive")` + `focus_handle`，`f` / `Escape` 照常进入/退出；`PosterWall`（海报墙）与 `KineticLyrics`（动感歌词+频谱）完全保留，右上可一键互切与退出；`KineticLyrics` 进度同样采用 `.commit_on_release()` + `track_epoch` 守卫，音量采用 `.live_change()` |

## 4. 留待 Dot 后续集成的接口与待实现原版细节

- 浮岛封面单击进入 Now Playing 与 720ms 可反向连续展开/收回动画（需 `app.rs` / `controls.rs` 协作承载共享封面 morph 容器）。
- 播放详情内嵌悬浮队列抽屉（目前点击左下队列按钮会置 `show_queue=true` 并退出全屏以打开真实队列侧栏，不伪造空抽屉）。
- 后端“无尽模式”状态与长按模式按钮切换契约。
- 歌词显示偏好设置项（对齐方式、锚点、字号、译文/音译开关、弹簧滚动、非活动行模糊）。
- 评论数据源、下载动作与在线动态封面 / MV / 直播波形接口。
- 全屏状态下唤起独立 `OpenEqualizer` 设置窗口时在不同系统/合成器上的置顶层级行为（Linux/Windows 实机待核）。
- 视觉上待后续专项：`Overflow` 满溢布局、动态/模糊封面背景风格及液态玻璃着色器。

## 5. 可复核重放、宿主单测与编译命令

```sh
bash scripts/prepare-meliora-preview.sh ../meliora-np-preview
git -C ../meliora-np-preview apply --check -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"
git -C ../meliora-np-preview apply -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"
git -C ../meliora-np-preview diff --check
git -C ../meliora-np-preview apply --reverse --check -- "$PWD/vendor-patches/meliora/0003-listenfree-now-playing.patch"

# 独立执行纯逻辑测试（因 pub(super) 必须通过宿主文件引入）
cat > /tmp/lf_layout_host.rs <<EOF
#[path = "$PWD/../meliora-np-preview/src/ui/immersive/listenfree_layout.rs"]
mod listenfree_layout;
EOF
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustc --edition=2024 --test -D warnings /tmp/lf_layout_host.rs -o /tmp/lf_layout_host
/tmp/lf_layout_host
```

在有 `crates.io` / 离线缓存的环境复跑完整构建、测试及真实媒体交互回归：

```sh
# Linux 完整构建与单测
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo build --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu -j4
RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu cargo test --offline --locked --no-default-features --bin meliora immersive:: --target x86_64-unknown-linux-gnu

# 合成媒体夹具（见 docs/rust-gpui-smoke.md）
python3 scripts/smoke-now-playing.py ../lf-np-media

# Windows x64 MSVC（目标机器）
cargo check --locked --no-default-features --bin meliora --target x86_64-pc-windows-msvc
cargo test --locked --no-default-features --bin meliora immersive:: --target x86_64-pc-windows-msvc
```

## 6. 本轮实际验证结果、指纹与已知限制

- **运行环境**：Ubuntu 24.04.5 LTS x86_64（remote devbox），`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，已安装 target：`x86_64-unknown-linux-gnu`。
- **AGY 本轮已通过**：
  1. 新目录 `bash scripts/prepare-meliora-preview.sh`（默认顺序应用 `0001` + `0002` + `0004`）后执行 `0003` 的 `git apply --check`、`apply`、`diff --check`、`apply --reverse --check`，全部退出码 `0`；`git status --short` 确认仅含 `0001`（4）+ `0002`（3）+ `0004`（1，另改 `controls.rs`）+ 白名单（3），无越界文件。
  2. **重放后的 12 项 SHA-256 指纹**（前置 8 项源文件及 `Cargo.lock` 与 `docs/rust-gpui-smoke.md` 完全一致）：
     - `95b6f76e2c542de7d1555442040ba57fa15404e80ea65623957567b92870f774  crates/meliora-core/src/paths.rs`
     - `5250e21dcfa3f1c0e50ea13c79d9c708bbf3641d66d4a7fc853de943a9874f83  crates/meliora-settings/src/scan.rs`
     - `115e434d75086d9a3f47069f327108515a7a5f60f4666676e869ec708b95833d  crates/meliora-ui-core/src/components/slider.rs`
     - `e50cd58a7678092491641a0d0db44a3718e7f9a6c5ecc6712a72fc4a00dbcc5e  src/main.rs`
     - `86b380699eda99fc18af1593ba827e763575abb479e7235e3dfa17de49b11f11  src/tray/windows.rs`
     - `9aa3303476e129371dc636bc87522474800c8f5e6483848ca2a391b89b904883  src/ui/app.rs`
     - `dedc444b1f90414625064b01d1512c6b7e5f37dc948e3b5cd93ce1d06b6921d9  src/ui/controls.rs`
     - `f82a070bab56706a0311e3e53b90dc9c869a43bfe5e6c9e99d3bb23a10098ea9  src/ui/controls/info_section.rs`
     - `b47bc1d73d257ed0fdacb50effad1d1666d14d835c673229558a5ffd242d7464  src/ui/immersive.rs`
     - `da56590d23ee00b5b712238c3812f0e167027af12f1810ac92d4f24ec49a6037  src/ui/lyrics.rs`
     - `068ea0e4038641a6088990c5bf1d63fe96591c82af2b294603685f9d1fbbdcb1  src/ui/immersive/listenfree_layout.rs`
     - `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2  Cargo.lock`
  3. `RUSTUP_TOOLCHAIN=stable-x86_64-unknown-linux-gnu rustfmt --edition 2024 --check`（重放目录 3 个白名单文件）：通过（`REPLAY_RUSTFMT_OK`）。
  4. 宿主文件编译并运行重放目录的 `src/ui/immersive/listenfree_layout.rs`（`rustc --edition=2024 --test -D warnings`）：**9/9 通过**（0 警告、0 失败，耗时 `0.00s`），新增 `word_progress_predicate_covers_interlude_skips_and_paused_seek` 覆盖合成夹具第一行 `3950→4000ms` 末字收尾、`4000→4250ms` 间奏停绘、`2500↔4500ms` 前/后跳边界、暂停同间奏定位、零时长词及溢出保护。
  5. 多行 `tr!` / `tr_noop!` 审计：白名单 3 文件重复默认定义 **0**，31 个 `immersive.rs` 引用键在 `src/` 中缺失定义 **0**；`SLIDER_CHANGE_INTERVAL` 与 `.change_interval(` 在 `src/ui/immersive.rs` / `src/ui/lyrics.rs` 中残留 **0**。
- **未通过 / 环境阻塞（如实记录）**：
  - 本 VM 无法访问 `index.crates.io` 且 `/opt/cargo` 无 `registry`/`git` 缓存，**未重跑** `cargo check` / `cargo build` / `cargo test --bin meliora immersive::`。
  - 编译期注意：`src/ui/lyrics/lrc.rs` 不在白名单且未修改；`parse_lyrics` 移除调用后，`lrc::interpolate_missing_words` 在非 test 编译目标下可能触发一条 `dead_code` 警告（非错误）。
- **未测项（待 Dot 复核与后续实机验收）**：
  - 修订版 `0003` 的完整 Linux `cargo build`、翻译生成器 0 冲突实跑、`immersive::` 单测、Xvfb 真实交互回归（确认进度松手一次提交、音量即时跟随、切歌世代守卫、封面圆角无方角外露、逐字收尾绘制与间奏停绘）。
  - Windows x64 GNU/MSVC 交叉与原生构建、Windows 实机启动/音频/EQ 层级、长 CJK 渲染与字体回退、100%/125%/150% DPI、165Hz 帧时间、内存、功耗、液态玻璃/模糊背景及依赖分发许可放行门。
