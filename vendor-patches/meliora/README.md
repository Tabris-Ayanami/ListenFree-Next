> **历史归档（2026-12-22）**：直接维护的正式 Rust 工作区位于 `rust/listenfree/`；以下为迁移及早期测试历史，不再使用新增 UI 补丁来开发产品。历史准备脚本只供复现对照。请以根 README、AGENTS.md 和正式源码为当前入口。

# Meliora 底座候选：本地预览隔离补丁

上游 [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4)，固定提交 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`。初始 0001 补丁修改四个源码文件；后续增量补丁仍复用上游工程而非提交整份上游源码。保留[上游 Apache-2.0 许可](LICENSE-APACHE.txt)。这不是最终底座决定，不是产品发布包，也不包含上游字体等资产。

- 首启或配置缺项时不自动索引 Windows 音乐库；文件监视默认关闭。明确选择的目录和监视偏好仍可使用。
- 采用预览专用数据/日志根、重启交接名、Windows 互斥量及托盘激活窗口类。启动路径不调用上游旧目录迁移。
- 初始 0001 只用于本地播放原型；当前 0010 允许显式 `online_sources` 公共传输，仍禁止上游更新器和 `kugou` 账号特性，默认本地模式不变。本项目后续的授权音源验收不变。

从仓库根目录用 Bash（Windows 可用 Git Bash）将源码准备到一个**不存在**的独立目录。脚本只获取固定上游 commit、检验并按顺序应用 0001–0008、0010–0012（`--baseline-only` 仅重放 0001）；不会覆盖现有目录、读取个人 `.env`、构建或启动程序。后续构建也不要复制旧 `.env`，上游 `build.rs` 会读取它并向编译环境传变量。

```sh
bash scripts/prepare-meliora-preview.sh ../meliora-local-preview
cd ../meliora-local-preview
```

Windows x64 构建在 Visual Studio C++ 工具链、Windows SDK、CMake 和 Rust MSVC 目标就绪后运行。只做本地预览，不开启 `kugou`、`online` 或 `online_sources`：

```powershell
cargo test --locked --no-default-features -p meliora-settings -p meliora-core
cargo build --locked --release --no-default-features --target x86_64-pc-windows-msvc
```

**源码准备已实测**：Debian 13 上从官方仓库获取精确提交，在含空格的新目录重放补丁，与前一工作副本的四文件 diff 一致；既存目录的哨兵文件未被覆盖。Windows Git Bash 尚未实测。

**此前测试**：重放补丁并逐字节比较四个修改文件；Debian/Rust 1.100.1 下，将修改后的实际 `scan.rs` 与 `paths.rs` 放入最小测试 crate，用上游锁文件版本（含 serde/camino/directories）复跑离线 Release **6/6**，覆盖缺省扫描、显式路径、隔离标识和日志路径。这些是模块测试，不是上述 Windows MSVC 构建或 Windows 进程；互斥量、托盘、迁移哨兵、无网络首启和实机音频仍待验证。

依赖观察：上游锁定的 `serde 1.0.229` 可按锁文件取包并通过上述测试，但 Cargo 拒绝新解析这个已撤回版本。[Serde 维护者说明](https://github.com/serde-rs/serde/issues/3088#issuecomment-7533912106) 指向较旧工具链的 Cargo 版本回退解析问题。不要为此手改锁文件；应独立更新并测试新锁，再考虑分发。AAC 与第三方素材许可仍需核对；从固定上游七个 TTF 的内嵌元数据已核对 Inter 和 Lexend 标注 OFL 1.1，Roboto Mono 标注 Apache-2.0，这不是完整的字体分发核验。继续按 [Windows 试播与首启验收](../../docs/rust-gpui-smoke.md) 执行。

## 本地预览源码构建核验

固定上游 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4` 和隔离补丁（Git blob `b52b83fa6a95b5529ae182284c91cb75b2a83b09`）。上游 `Cargo.lock` SHA-256 为 `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2`，未修改锁文件或减少解码特性。这是可复现的编译核验，不是性能结果。

- **Debian 13 x64 / Rust 1.100.1**：`cargo check --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu` 通过，覆盖整个应用目标以及 GPUI Linux 路径。无管理员权限的环境需提供完整开发包，Debian 的 `libfontconfig1-dev` 是过渡包，另需实际的 `libfontconfig-dev` 与 `x11proto-dev`。未链接或运行 Linux 应用。
- **Windows GNU x64 交叉检查 / MinGW-w64 GCC 14.2 POSIX**：未修改依赖时，`cargo check --locked --no-default-features --bin meliora --target x86_64-pc-windows-gnu` 在 `fdk-aac-sys 0.5.0` 的 C++ 编译失败。其 `common_fix.h` 在 MinGW 的 LLP64/x86_64 条件下重复声明 `fMin`/`fMax`：`FIXP_SGL` 本就是 `SHORT`；不要假装系统是 LP64，也不通过关闭 AAC 绕过。应用图标资源单独用 MinGW `windres` 得到 x86-64 COFF，这不是应用链接通过。

- **Windows GNU x64 复测通过（仅类型检查）**：在隔离的 Cargo 缓存中，保留已存在的 `FIXP_SGL` 重载，仅去掉 `common_fix.h` 中 `!defined(_MSC_VER) && defined(__x86_64__)` 条件下重复的两条 `SHORT` 重载；未替换算法、编解码器或架构宏。原头文件 SHA-256 为 `e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6`。用同一命令追加 `--offline` 复测通过，测试后恢复原头文件并逐字节核对。该兼容性验证未写进产品补丁、未分发改过的第三方代码，也没有链接、执行或试听 Windows 应用。

后续先保留解码能力并验证完整链接；Windows MSVC 是上游支持的发行构建路线，仍须构建和运行本隔离版，随后执行首启哨兵、曲库、歌词与 WASAPI 试播。

## Windows GNU 可执行文件交叉链接（2026-12-21）

在 Debian 13 云端从干净 checkout 复用 `0001`，沿用上节固定 Meliora/GPUI 提交与锁文件、同一临时 AAC 重载修正；未应用浮岛 PR #11。MinGW-w64 GCC 14.2 POSIX + Rust 1.100.1，使用 `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build --offline --locked --no-default-features --bin meliora --target x86_64-pc-windows-gnu -j 1`。此前 `-j 4` 在编译 `windows 0.61.3` 时遇到 SIGKILL；已用单任务完整链接成功。离线前需按原锁准备 Windows 目标和 Linux 宿主两侧的依赖。构建后恢复临时修改的 AAC 头文件并用 `cmp` 核对。

- 输出为 **x86-64 PE32+ Windows 控制台子系统**（dev，非优化版本），`232430281` 字节，SHA-256 `a213197a59775f16a07c7a3c2dad6ce869691b6228d1f09f038d00d00c94facb`。
- `objdump -p` 核对了包括 D3D11、DirectComposition、DirectWrite 和 MMDevice 在内的导入表；仅为静态检查，不证明能启动或真实输出音频。无实机帧率、内存或功耗数据，文件大小不代表运行占用。
- 该文件是云端验证产物，未上传或发布。AAC NOTICE 还需核对源码提供、修改声明、独立专利条款和分发范围。下一道门槛：Windows 干净环境首启、仅索引合成曲库、连续播放与 WASAPI 实听，并验证正式 MSVC 路线；本轮没有可供分发的安装包。

## 已集成播放浮岛（2026-12-22）

PR #11 的精确 head `a27735a705731d2dafc2979abbe7c7606a2dc37c` 已 squash 合入 `476214a44555e4aedea28c388e6ae2c13861359f`。默认源码准备脚本同时应用 0001 和 0002；不需再次手工应用 0002。实际验证两个含空格的新目录：默认生成七个修改文件且完整 diff 等于审查副本；`--baseline-only` 生成四个修改文件；既存目录拒绝覆盖。Windows Git Bash 未实测。最新测试与限制见 [验收记录](../../docs/rust-gpui-smoke.md)。

## 共享滑杆交互补丁 0004

Dot 独立修订浮岛进度及共享组件，`0004-shared-slider-interaction.patch` 仅涉及 `crates/meliora-ui-core/src/components/slider.rs` 与 `src/ui/controls.rs`，不更改 AGY #12 的详情页文件。源码准备默认按 0001 → 0002 → 0004；0003 仍在 PR 审核。历史基线仍为 `--baseline-only`。详情页使用 `.commit_on_release()`（仅预览，放开一次提交）及 `.live_change()`（仅不同指针值、即时提交），旧节流调用默认不变。实际 Linux 交互及编译核验见 [验收记录](../../docs/rust-gpui-smoke.md)。

## 便携配置补丁 0005（2026-12-22）

`0005-portable-preview-profile.patch` 只改路径管理和启动入口。默认准备脚本顺序 0001 → 0002 → 0004 → 0005（0003 仍待审核）。普通启动保留现有 `ListenFreeNextPreview` 标准数据路径；若可执行文件旁存在精确标记文件 `ListenFreeNext.portable`（内容为单行 `ListenFree Next Preview portable v1` 加 LF），自动使用旁边专属 `ListenFreeNextPreview-data/data` 与 `.../logs`。内部重启和 Windows OS 重启均通过同一旁置标记选择路径，无需环境变量。无 marker 不产生便携目录；marker 不合法、既存根无本应用专属标记、根/入口被 symlink 或 Windows reparse point 重定向，一律退出，不悄悄回退或覆盖其他数据。只检查根和直接路径，不递归扫描缓存；本特性不改变曲库记录原有路径语义或系统音频驱动管理。

Windows 可执行文件尚未实际运行。Linux 上实际空库和显式合成导入通过，Windows GNU x64 完整交叉链接通过。便携标记并不等于分发许可，更不包含个人音乐或源脚本。详见 [操作和验收](../../docs/rust-gpui-smoke.md)。

## 经典播放详情集成（2026-12-22）

PR #13 已验证并合入 `933b67d57737485bcf9df3e73b91af64a6eaf461`。默认准备脚本现按 0001 → 0002 → 0003 → 0004 → 0005 重放，虽然 0003 的新滑杆接口依赖 0004，补丁修改路径不重叠，全部重放后再构建即可。与实际已编译验收的候选 11 个源码指纹逐字节一致，Cargo.lock 不变；禁止再手工重复应用 0003。使用本目录完整源进行后续构建。[复测报告](../../docs/rust-gpui-smoke.md)。

## 无封面背景回退补丁 0007（2026-12-22）

默认准备脚本现顺序为 0001 → 0002 → 0003 → 0004 → 0005 → 0007（0006 是独立曲库任务 #14，尚未集成）。0007 只修改 `src/ui/immersive.rs`：本地确定无图时停止无效重试并淡出上一首背景，暂时性失败有界重试，并校验曲目 epoch 避免迟到任务覆盖当前背景。实际 Linux GPUI 合成三曲切换、快速返回复测通过；Windows x64 完整交叉链接通过，准备脚本与构建源 11 个文件指纹相同。具体数据见 [验收记录](../../docs/rust-gpui-smoke.md)。不声称已通过 Windows 实机或性能指标，未分发。

## 已集成本地歌曲页 0006（2026-12-22）

PR #15 精确 head `cdf2e21d3198e5ea89481afc2c0f4d69056eedea`、blob `30e8587e3fc2492d08bab38b1b0fc45acbc7aea8` 已经独立审核并合入 `3b5aba3d7d4cbed5feeb06252567b964f271b9ab`。默认准备脚本现在顺序 0001–0007；含空格目录重放并核对 18 个实际构建源文件全部一致，原锁不变。Linux 实际 515 曲库、输入交互、重启持久化回归和 Windows x64 完整交叉链接已通过；Windows 实机、许可和最终视觉仍待验收。[实测记录](../../docs/rust-gpui-smoke.md)。

## 公共 HTTP 传输补丁 0010（2026-12-22）

PR #18 已合入 `67f2926d488b1f7a4a7b523ab038b318bc450c3b`，默认源码准备顺序 0001–0007、0010；无需手工重复应用。保留无 feature 的默认本地预览，独立开发验证时用 `bash scripts/build-meliora-preview-gnu.sh PREPARED_SOURCE NEW_OUTPUT dev http` 显式启用 `online_sources`。100/100 media 测试、两个实际 Linux 回环 HTTP→本地队列运行、默认本地 Linux 完整重编译、Windows GNU x64 HTTP 完整交叉链接通过。无真实 provider 或 Windows 硬件验收，不发布构建。详细见 [HTTP 验收](../../docs/online-http-preview.md)。

## 清空队列与停止进度补丁 0011（2026-12-22）

按旧 ListenFree `PortableSession::clearQueue` 还原「清空列表」默认移除全部歌曲并停止播放；仍保留用户显式选择“保留当前曲目”。停止事件同时清零 UI 播放时间镜像，暂停行为不变。补丁只涉及 `crates/meliora-settings/src/playback.rs` 与 `src/ui/playback_bridge.rs`，不修改 AGY #17 队列面板白名单。精确补丁 blob `5b8f45f9fed22712724e696f8d9b6a33887c4bdc`，SHA-256 `9d6f46d10196b9ba5229a393501bdffe0e70ad4995d47720e5a64aafe47b6636`，数字顺序重放 26 个源指纹与构建完全一致。

实际 Debian13/Rust1.100.1 settings 34/34（含缺省和显式保留偏好两项）、Linux 完整 dev 链接（ELF SHA-256 `6e08aa90a2125e27e8e0b554c0b4104cd43abf004a329236b1e557a2a04fb095`）；实际 GPUI Xvfb+虚拟 PulseAudio，初始 515 曲库/516 队列且设置没有该键，播放提交 PCM 后点击原始 Clear，持久化成为 0 首、position=null、playing=false、界面底栏 00:00/00:00。Windows GNU x64 完整交叉链接（237 MB dev，PE SHA-256 `adac1c819fe808ed50f0e17702638af5d4bf0f2fd191c6a7f3a2ede7c50882e4`，FDK 头恢复），未执行或分发。#17 新面板本身仍待 AGY 视觉修复，未合入，不混淆两项成果。

## Root 测试入口修复 0012（2026-12-22）

仅测试代码：GPUI wildcard import 遮蔽 Rust 内建 test 属性导致递归展开（并非增加 recursion_limit 就能解决）；改用显式内建 `#[::core::prelude::v1::test]`。上游 Kugou 专属 i18n 测试使用 `#[cfg(feature = "kugou")]`，本隔离预览继续禁用该功能，不开启账号服务。无运行时代码变化。补丁 blob `36c7d2e5b895af0fff4ed07cbacec09a4c7310d9`，SHA-256 `782d82a70a91cbb3fda500a11ab13c160dd507e01ccf439d58c8c2f5e6a930ce`。

实际 Debian13/Rust1.100.1：默认主线 `cargo test --locked --offline --no-default-features --bin meliora -- --test-threads=1`，148 passed、0 failed、7 ignored（既有明确标记的 benchmark/scale probes，未改变忽略规则）。另外隔离候选 0008 + 0011 + 0012 的 `ui::queue` 23/23 通过（旧 13 + 新 10），不构成 0008 封面视觉验收，PR #19 仍待修订。Windows 应用运行态不变，交叉链接证据沿用 0011，Windows 测试二进制未执行。

## 集成真实播放队列 0008（2026-12-22）

PR #19 修订精确 head `54e4a1872cff2cd87428593f9fadcc2709472fcc`（补丁 blob `a2d38e2e6714e8c27341bedd31d2551e098b547b`）已合并 `2e87f1dac18bd34e822e4dc0fdbc52ac2e20eb8c`。默认数字顺序应用 0008 再应用 0010–0012。完整真实 Linux 根测试 158 通过、实际 515 首曲库、封面、定位、清空回归与完整 Windows GNU x64 PE 链接通过（SHA-256 `759d55bbccf5c1633f4e17a6e33351017b3497f6e7a3657980dc806a05b1af20`）。上方旧阶段描述仅为历史记录，不再代表当前待审状态。见 [队列验收](../../docs/listenfree-queue-panel-preview.md)。Windows 实机/许可/最终视觉仍待验收。
