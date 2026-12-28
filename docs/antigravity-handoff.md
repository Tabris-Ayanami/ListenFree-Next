# ListenFree Next · Antigravity 接手说明

2026-12-28，Windows x64。本次交接只改文档。**桌面体验版的产品源码基线为 `33e8aed64b4cdb800929107fa852b73ed6e7274f`**。后续文档提交会让仓库 HEAD 领先安装版，无需为此重编译或回退。

用户已批准持续开发，现在指定 Antigravity 接手。Codex 的每小时自动开发已确认暂停，Dot 保持暂停。交接时工作树原本干净，没有进行中的 Cargo 构建。日常技术问题自行处理，按功能提交和验证。**用户有空再做交互检查。** 目前只做不打扰桌面的开发、构建和隔离静音测试，不启动 GUI、不抢焦点、不关闭用户程序，也不等待用户验收才做下一项。

## 1. 从这里开始

在 PowerShell 中打开本地工作树。不要切换到旁边的 `ListenFree-Next`，那里检出的是 `main`。

```powershell
Set-Location -LiteralPath 'F:\player\lx-music-desktop-master\ListenFree-Next-local'
git status -sb
git worktree list
git log -5 --oneline
git fetch origin dot/rust-gpui
git rev-list --left-right --count origin/dot/rust-gpui...HEAD
```

- 本地 `codex/local-next` 跟踪 [origin/dot/rust-gpui](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/rust-gpui)，共用同一条开发历史。上面最后两个数分别是远端独有、本地独有的提交数。若远端领先或有未提交改动，先查明并保留，禁止强推或硬重置。
- 正式工作区 [rust/listenfree](../rust/listenfree/README.md)，下文 `ui/` 指 `rust/listenfree/src/ui/`。技术路线固定为 Rust、GPUI、Meliora 和自定义 GPU Shader。音源宿主在 `rust/sourcehost/`。不重放旧版 UI 补丁，不引入第二套 GPUI。
- 原版只读。QML 在 `..\ListenFree-desktop\music_player_desktop\`，控制器在 `..\ListenFree-desktop\src\qmlbridge\`。两者是同级源码目录。请先对照 `AppShell.qml`、`components/AppTheme.qml`、对应组件、控制器与 Shader，再改尺寸、排列、时序或交互。Apple Music 只作光学和动效参考。
- 必读 [AGENTS](../AGENTS.md)、[协作规范](collaboration.md)、[架构](architecture.md)、[产品](product.md)、[开发计划](development-plan.md)、[验收标准](validation.md)。下文记录现场进度，历史文档中的云端限制或待办可能已过时。

## 2. 建议第一项工作 · 混合歌单中点播本地歌曲

**静态审查发现，尚未做 GUI 复现。** 在替换队列模式下，歌单内一首未获授权的在线歌曲可能导致另一首可用的本地歌曲也无法点播。

1. 阅读原版 `pages/CollectionPage.qml`、`components/SongTable.qml` 和 `portable_session.cpp` 的 `enqueueTrack`、`playAll` 及单曲激活逻辑，区分点播、全部播放、随机播放和加入队列。
2. 从 `ui/library/playlist_view/song_table.rs` 的 `play_from_playlist_item` 与同目录 `catalog_row.rs` 跟进 `ui/library/playlist_view.rs` 的 `mixed_queue`。当前收集成 `Option<Vec<_>>`，任一项失败会拒绝整批。授权入口在 `ui/library/mixed_catalog.rs`。页头走 `playlist_view/listenfree_header.rs`，过滤列表与完整列表的上下文不同。
3. 先写隔离回归。用临时本地 WAV、无授权的在线元数据和另一首本地 WAV，覆盖选中首尾、重复标题、过滤后点播、当前队列非空及授权撤销。核对原版行为后决定如何处理不可播项。确保选中的本地曲目可播、顺序与身份正确，失败不清空旧队列，不对未授权项发起解析或播放，也不静默报告整批成功。
4. 继续检查本地与在线互切、下一首预解析、失效 URL 刷新、连续播放及音质切换。入口为 `crates/meliora-playback/src/thread.rs` 的 `maybe_prepare_next`、`thread/audio_engine.rs` 和 `crates/meliora-core/src/media/http_source.rs`。目录返回结果不代表已取得音频授权。

## 3. 当前完成度和验收边界

| 领域 | 已落地及证据 | 仍需确认 |
| --- | --- | --- |
| 本地歌词 | `9dedeb2`、`e80f28e`、`33e8aed`。同时间戳的译文和罗马音归入辅助行，优先保留有真实逐字时间的原文。扫描和播放优先同名 LRC，再读实时标签。播放还优先处理待写入的匹配结果，必要时回退到库记录或明文 KRC。已用临时 FLAC、MP3 复现并修复旧库记录遮盖原文的问题。 | 无标记且顺序异常的多语行仍可能歧义。没有真实时间的行不生成伪逐字。尚未用用户歌曲或新版 GUI 验证。 |
| 歌词模糊 | `31d34a7`。原开关下已增加“歌词模糊强度”，0–200%，默认 100%。关闭保留数值，设置持久化、备份恢复和焦点曲线已测试。 | 核对侧栏和经典详情实际模糊、滚动、切歌及 DPI。背景模糊和其他沉浸模式的独立效果要分开验收。 |
| 搜索和下载 | `dd33ccd` 接通在线歌单目录搜索与空输入返回，本地筛选留在本地。`4f80001` 把下载元数据整理移至点击时。`96e8eb3` 避免缓存 Icecast 空响应。 | 在线平台实播、账号与下载全流程待授权验收。Icecast 上游曾返回空目录，不能据此宣称电台已恢复。 |
| 音源与核心 | Windows 下通过 QuickJS / LPAC 隔离测试、合成回环 Range 读取与刷新、B 站格式分片跳转。独立核心静音测试覆盖并发启动、客户端断开续播、无尽模式、历史落盘和重启去重。 | 未验证私人 JS、真实账号、实际听感、跨进程全部在线业务及新版本 GUI 恢复。独立核心尚未默认启用。 |

**歌词排查路径**　原版 `portable_session.cpp` 的 `loadLyrics` → 新版 `ui/lyrics.rs` 的 `load_lyrics_off_thread`、`read_local_lyrics` → `ui/library/track_editor_io.rs` 的 `playback_embedded_lyrics` → `ui/lyrics/lrc.rs` 的 `focus_rows`、`restore_matching_timing`。扫描在 `crates/meliora-library/src/scan/decode.rs`。同名文件与内嵌歌词仅在文本和时标匹配时补回逐字时间，不改用户文件。若再次出现日文罗马音或英文译文抢焦点，先检查原始行顺序、标签类型和解析后主辅行，再查渲染时钟。

**分支与迁移**　咪咕候选 `5e8fef7` 已是产品基线的祖先。QQ 候选 `60a9552` 没有整支合入，已通过 `79a299d` 选择性移植。现有迁移 `20261227000002_kugou_catalog.sql`、`20261227000003_migu_catalog.sql`、`20261227000004_qq_catalog.sql` 均在 `rust/listenfree/migrations/`。不要重合旧分支、覆盖字段、修改已应用迁移或复用编号。新增迁移先核实整个目录，验证旧库升级、歌单顺序及回退。

## 4. 后续优先级

- **P0 视觉与交互**。用户仍认为整体粗糙。优先对照 `components/FloatingPlayer.qml`、`GlassSurface.qml`、`LyricsPanel.qml`、`pages/NowPlayingPage.qml`。新版入口为 `ui/controls.rs`、`ui/controls/{island_motion,listenfree_island_geometry,glass_light}.rs`、`ui/immersive.rs`、`ui/immersive/` 和 `ui/lyrics/presentation_motion.rs`。先验证滚动内容在浮岛下实时采样、折射、边缘高光与前景清晰度，再验快速反向展开、音量拖动、共享封面连续过渡、流动背景、弹性滚动和逐字高亮。覆盖深浅色、多尺寸和缩放，再扩展侧栏、队列、菜单和弹窗。光学实现见 [GPUI 依赖说明](../rust/listenfree/vendor/gpui-ce-optics/README.md)。不要只改生成的依赖目录。Shader 存在或测试通过都不能代替 Windows D3D11 实际画面。
- **P0 业务与设置**。逐项核查本地库、洛雪 JS、网易云账号与推荐、B 站分 P 和 MV、酷我、酷狗、QQ、咪咕、收藏、评论、下载、电台、播客、快捷键、托盘与系统媒体控制。按 [设置清单](settings-qml-inventory.md) 对照 `pages/SettingsPage.qml` 和控制器，核对顺序、默认值、值域、持久化及实际生效。已授权新增项只有刷新率“无上限”和歌词模糊强度。保留 60/90/120 Hz，默认 60 Hz。
- **P1 独立核心**。`ui/app.rs` 仍检查 `LISTENFREE_CORE_PROFILE` 和 `LISTENFREE_CORE_MODE`。先在独立临时配置验证 UI 进程真正退出后的播放、在线切换、历史、媒体键和托盘，再验崩溃重连、恢复及 GPU 资源释放。功能等价后才切换默认模式，隐藏窗口不等于卸载 UI。
- **P2 同机性能**。Qt 与 Next 使用同曲库、音质、画质、效果和窗口条件，目标 2560×1600、165 Hz。测整棵进程树的私有工作集、私有提交、CPU/GPU、显存、功耗、启动、切歌、长时增长、帧时间 P95/P99 和掉帧。已有 `scripts/measure-windows-tree.py`。早期约少 70 MB 和下载按钮微测不能作为整机结论。

## 5. Windows 构建、验证与更新

已安装 Rust 1.100.1、VS 2026、MSVC、Windows SDK、CMake。保留 `rust/listenfree/target` 增量缓存。源码完成并本地提交后，在仓库根目录的 PowerShell 执行。下面的命令只创建新构建目录和隔离测试数据，不启动播放器窗口。

```powershell
$ErrorActionPreference = 'Stop'
$bundle = Join-Path $PWD ("artifacts/windows-x64-local-" + [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss'))
./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 8 -Offline -RunTests -OutputDirectory $bundle
if ((Get-Content "$bundle/BUILD.txt" -First 1) -ne "Source: $(git rev-parse HEAD)") { throw '源码版本不匹配' }
python -B rust/sourcehost/tests/windows_sandbox_smoke.py "$bundle/listenfree-sourcehost.exe"
if ($LASTEXITCODE) { throw '音源隔离测试失败' }
$previous = $env:LISTENFREE_TEST_SILENT
try {
    $env:LISTENFREE_TEST_SILENT = '1'
    foreach ($suffix in @('-autostart', '', '-endless', '-history')) {
        python -B "scripts/test-listenfree-core$suffix.py" "$bundle/listenfree-core.exe"
        if ($LASTEXITCODE) { throw "核心测试失败 $suffix" }
    }
} finally {
    $env:LISTENFREE_TEST_SILENT = $previous
}
```

Python 的无尽模式和历史测试在 Windows 需 psutil。离线缺依赖时按 [Windows 验收说明](windows-local-acceptance.md) 预取。`build.rs` 可能改写 `rust/listenfree/translations/en.json` 和 `meta.json`。对照构建前后的 Git 差异，保护原有人工改动，避免提交无关生成内容。

**最近验收证据只在本机 `artifacts/`。** `indexed-red.log` 是修复前失败记录。`indexed-final.log` 记录 636 项界面逻辑测试通过，`indexed-libs.log` 记录 941 项库测试通过，均有默认跳过项。`indexed-source-range.log` 单独记录两项合成回环测试。`indexed-release.log` 和 `indexed-core-regression.log` 对应本次构建与独立核心静音回归。`scripts/test-windows-portable.py` 和 `scripts/test-windows-core-recovery.py` 会开窗口，留待用户方便时运行。

| 交付物 | 当前路径 |
| --- | --- |
| 唯一本地便携版目录（F 盘） | `artifacts/ListenFree-Next/`（含 `ListenFreeNext.exe`、`listenfree-core.exe`、`listenfree-sourcehost.exe`、`BUILD.txt`） |
| 快捷方式 | Windows 桌面 `ListenFree Next.lnk` → 直接指向 `artifacts/ListenFree-Next/ListenFreeNext.exe` |
| 用户配置 | `artifacts/ListenFree-Next/ListenFreeNextPreview-data/`（原位保留，禁止删除或提交至 GitHub） |

### 本地更新与存储保留规则（2026-12-28 确立）

1. **单一便携目录（不再复制 C 盘副本）**：所有验证通过的 Release 构建直接原子覆盖到 F 盘 `artifacts/ListenFree-Next/`，桌面 `ListenFree Next.lnk` 固定指向该目录。
2. **源码与历史回退由 GitHub 托管**：每次验收通过即 `git push origin HEAD:refs/heads/dot/rust-gpui`，本地不再囤积历史 `artifacts/windows-x64-local-*`、测试快照、日志或 `.listenfree-next-*` 回退副本；`update-listenfree-portable.ps1` 在新版本 SHA-256 校验通过后自动清理临时 staging/previous 与本次 `windows-x64-local-*` 源目录（仅当明确传入 `-KeepBackup` 时保留）。
3. **用户运行数据与源码严格分离**：`ListenFreeNextPreview-data/` 存有本地曲库 DB、歌单、设置、导入的洛雪 JS 音源与账号凭据，**不会上传到 GitHub**，每次更新必须原位保留。
4. **Cargo 缓存裁剪**：只保留 `--target x86_64-pc-windows-msvc` 所需增量缓存；避免使用无 `--target` 的默认三元组编译，测试完成后定期清理过期的 `target/debug`、`target/release` 及旧哈希 `.pdb`。

交接时已核对快捷方式，安装目录的主程序、音源宿主、核心和 `BUILD.txt` 均与干净构建逐一匹配。以后只在验证通过且目标未运行时更新。脚本若拒绝更新，保留构建目录并查明原因，不强行关闭程序。

```powershell
./scripts/update-listenfree-portable.ps1 -Bundle $bundle -DesktopShortcut
git status -sb
git diff --check origin/dot/rust-gpui..HEAD
```

更新脚本返回的 `Previous` 是本机回退副本，可能含私人配置。不要上传或覆盖新数据。确认提交范围与远端历史后，按既有授权执行 `git push origin HEAD:refs/heads/dot/rust-gpui`，再核对远端提交。禁止修改 `main`、`dot/native-dev`、其他远端分支、工作流、权限和计费。禁止公开发行、额外付费、上传私人音乐、歌词、脚本、凭据或日志。原版 Qt 始终只读。
