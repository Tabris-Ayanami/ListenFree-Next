# Windows Preview 1 · 测试入口

隔离版已链接为 Windows x64 PE，Windows 实机打开与出声仍未验证。下面是执行方法和证据边界，**不是 Rust 版 ListenFree 的发布说明**。用干净的 Windows 测试配置，只导入合成 `library` 子目录，不污染原曲库，不用个人歌曲或账号。上游 Meliora 与将来的私有产品预览分开记录。

## 已核验基线

- Meliora v0.0.9 tag 与 Windows x64 Release 构建的源码 SHA 都为 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`；[Windows x64 原生 CI job](https://github.com/li-ming1/meliora/actions/runs/46664245954/job/142701723357) 显示构建和打包成功。
- 云端核验[上游下载](https://github.com/li-ming1/meliora/releases/tag/v0.0.9)：ZIP 13,167,860 字节，SHA-256 `ea518c7a29fa9aa3c8ff5e356d60f50004a0478411963003707c9009fd4a132d`；内部 `meliora.exe` 32,894,464 字节，SHA-256 `2208c2fca9b4a9f6584b99304ebc54ef57c3f96501def7af4d1b628193579ede`，PE Machine AMD64。ZIP CRC 全部通过。大小只是文件占用，**不是运行内存、启动耗时或帧率**。
- 源码确认 CPAL 输出、播放器工作线程、相邻曲目后台预打开、独立曲库 SQLite、HTTP Range (Read/Seek) 及窗口/系统媒体接口。预打开的首次阻塞连接不可即时中止，取消只防止之后的工作被采用或重试；需量化其成本。托盘并不等于退出 UI 进程后继续播放。
- 首次 Windows 实测记录：EXE 哈希、Windows 版本、设备与驱动、显示模式、声卡端点、配置与操作。不能用 Linux、Wine 或上游工作流代替 Windows 真实端点、高刷、功耗。

## 首启隔离：运行上游 Meliora 样本之前

**不要在日常 Windows 账号上首次运行未经修改的 Meliora ZIP。** 用一次性本地账号或 Windows VM，不连接个人音乐库、不挂载个人文件夹、不登录在线音源；测试本地播放时保持离线。下面是针对固定上游提交的源码核验，不是 Windows 实测。

- 上游在建窗前尝试[迁移旧 Meliora / Hummingbird 数据与日志](https://github.com/li-ming1/meliora/blob/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/crates/meliora-core/src/paths.rs#L34-L82)，包含跨盘复制后删除原目录的回退。不要用现有目录测试迁移，也不要把重命名 EXE 当隔离。一次性账号内确认旧 `li-ming1\meliora`、`mailliw\hummingbird` 数据不存在。
- 在**首次进程启动前**，用 UTF-8 无 BOM 在一次性账号的 `%APPDATA%\meliora\data\settings.json` 新建以下配置（已有配置或既有库则更换一次性账号，不覆盖）。替换示例路径为合成夹具 `library` 子目录的真实绝对路径，保持 JSON 转义；不要导入含 `reference.wav` 的父目录。已核对[读取路径](https://github.com/li-ming1/meliora/blob/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/src/ui/app.rs#L610-L641)和锁定 `directories 6.0.0` 的 Windows 数据目录实现。
  
```json
{
  "scanning": {
    "paths": ["C:\\Temp\\lf-smoke\\library"],
    "watch_for_changes": false
  },
  "update": {
    "auto_check": false,
    "auto_download": false
  }
}
```

- `scanning.paths` 缺失时会落到 [Windows 音乐库/用户音乐文件夹](https://github.com/li-ming1/meliora/blob/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/crates/meliora-settings/src/scan.rs#L17-L111)；启动后约一秒调起扫描。若要单测空库冷启动，显式用 `"paths": []`，另跑合成库的扫描耗时，不把两者混为冷启动数据。上游发行包启用了更新器；两个 false 避免检查或自动下载。测量时核对配置和来源，不能假设禁网替代了设置核验。

## 派生版的首启回归门

ListenFree 预览必须有自己独立的数据/日志位置、应用标识和 Windows 单实例锁，不调用上游旧目录迁移，不检查或下载 Meliora 发行版。本地预览仍能在没有网络时启动和播放。测试在一次性系统用户中分别为 Meliora、Hummingbird 和常规 Music 目录放置**合成**标记：启动前后比对它们的路径、文件内容和库记录，只有指定夹具出现在曲库，标记保持原样；验证上游与 ListenFree 能同时运行、两次启动 ListenFree 仍符合单实例约定。锁定执行文件 SHA、工作目录、配置和实际时序，先记录可用窗口，再单列首次扫描。隔离补丁 `0001` 已实现新路径、默认不索引、不迁移和更新器编译门槛，并完成[Windows GNU 交叉链接](../vendor-patches/meliora/README.md#windows-gnu-可执行文件交叉链接2026-12-21)。**这不是 Windows 首启验收结果。**

按以下两个独立步骤验证派生版，而不是把上游配置复制给派生版：

1. **无配置冷启**：准备一次性 Windows 测试用户与合成哨兵。确认 `%APPDATA%\ListenFreeNextPreview\data\settings.json` 不存在；离线启动隔离版。观察是否建窗、曲库是否仍空、上游旧目录与 Music 哨兵是否完好。若目录已存在，换干净测试用户，不覆盖。
2. **显式导入**：在同一个隔离测试用户内用设置只选择本页夹具的 `library` 子目录，关闭文件监视，按下文试播。重启后只应保留该测试目录；不得从无配置冷启的计时里混入首次索引。以后台实际工作完成且两首都出现作为首次扫描结束。

## 合成夹具与操作

从根目录执行，输出目录必须不存在。Rust 1.100.1 在云端以 `--edition=2024 -D warnings -O` 编译验证。另用 Python wave 校验两段 PCM 与整轨逐字节相等，ffprobe 核实为 stereo 48 kHz PCM，复用目录会拒绝。未在播放器加载它。

```powershell
rustc --edition=2024 -D warnings -O scripts/smoke-fixtures.rs -o "$env:TEMP\lf-smoke-fixtures.exe"
$out = Join-Path $env:TEMP ("lf-smoke-" + [Guid]::NewGuid().ToString("N"))
& "$env:TEMP\lf-smoke-fixtures.exe" $out
```

1. 依上述设置指向 `library`，确认 Unicode 文件名、滚动选择和两个文件能分别播放；用 `reference.wav` 对照连播波形。保持默认同一输出、无交叉淡入/淡出等处理；用回环检验额外静音、丢样或重样，而非凭听感宣称无缝。确认预加载日志及切歌耗时。
2. 播放、暂停、拖进度再放开、上一首/下一首、调音量、切后台再恢复、切音频设备。确认同名 LRC 正常跳行和拖动后同步；手工逐字与滚动验收仍须专用夹具和截图。基本阶段中仍记录未实现能力，后续按 [产品](product.md) 和 [验证](validation.md) 补齐。
3. 源码自行重编使用原生 Windows MSVC C++ 构建工具/SDK（含 `rc.exe`）、CMake 与 Rust；在固定 Meliora SHA 下先跑 `cargo build --release --locked --target x86_64-pc-windows-msvc`，再对照上游 job 的 feature 组合。标记命令实际结果，而不是假定本流程已经运行。

## 已执行的 Linux 播放回归（2026-12-21）

在 Debian 13 x64、Rust 1.100.1，用准备脚本从上游 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4` 重放 `0001`，原锁文件未变，不包含浮岛 PR。使用上游测试和合成波形，串行运行持有共享软件设备的测试：

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo test --locked --no-default-features -p meliora-playback -p meliora-settings --lib -j 4 -- --test-threads=1
```

- 播放 crate：**147 通过、0 失败、2 个默认忽略的基准未运行**。其中背压用例验证两段共 80,000 帧/声道都到达软件测试设备；接缝不断音、不同采样率的尾帧、S16/F32 样本一致性用例通过。
- 设置 crate：**32 通过、0 失败**，含缺失/部分配置不选默认音乐库，以及保留显式选择的路径和监视设置。
- 这些检查运行了实码与软件输出端，**没有**执行 Windows UI、WASAPI 回环、硬件切换延迟或 165Hz 测量，也未验证本页完整产品试播流程。

## Linux 图形与软件音频端到端试播（2026-12-22，北京时间）

本次测试隔离补丁 `0001` 加**未合并**的浮岛 [PR #11](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/11) 精确提交 `c90b611e50fd6ff31eab1f66b11589b99b6d8089`；不改 Meliora v0.0.9 固定上游或 `Cargo.lock`。Debian 13 x64 / Rust 1.100.1，`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu -j 4` 完整链接通过，ELF SHA-256 `8dd323d7472c6b85379ff62d845c913093913c5d86ab7747b2e49ef46b94cc93`。最小 Debian 环境需安装齐 XKB、XCB、FreeType 的运行库和开发包，否则动态链接无效或回落静态链接。

- **首启**：隔离 HOME/XDG、未预建配置；在 Xvfb 内观察到真实 GPUI 界面，日志确认 llvmpipe/Vulkan 软件渲染。SQLite 曲目表为 0，两套旧数据目录与 Music 内的三个合成哨兵内容及路径均未变。关闭后显式设置仅扫描合成 `library`，重启后 SQLite 恰好两首且不含同级参考 WAV。
- **试播**：通过真实曲库界面点播，播放与暂停、收起后恢复播放、重新展开、LRC 按时间换行、800px 窗宽下从 ⋯ 打开 ReplayGain 二级菜单均有实际界面截图。CPAL/ALSA 连接到独立 PulseAudio 17 定时虚拟输出，录制 monitor 的 48 kHz 双声道 S16 PCM，并与夹具逐声道检查周期和相位；109 / 137 样本周期的波形相关系数分别为 1.00000 / 1.00000（五位小数）。日志显示播放实际用上预打开的第二首；没有做样本级接缝比对。直接用 ALSA null 不按实时节奏消耗数据，不可拿那轮统计掉音或切歌性能。
- **新缺陷**：竖向音量拖动时，若第一次移动落在 33 ms 节流窗口且随后停住，滑块到约 36%、数字仍是 87%，松手才更新。复现和修订要求见 [PR 审查](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/11#issuecomment-7925057615)；草稿未合并。

这些结果不覆盖真实声卡、Windows/WASAPI、长曲库滚动、逐字歌词、正式视觉、165 Hz、CPU/GPU/内存/功耗。不要用软件端或调试构建推断这些指标。

### 浮岛音量拖动回归

编译好隔离版 Linux 应用并重放待测 `0002` 后，可用 [图形回归脚本](../scripts/smoke-gpui-volume-linux.sh) 对真实 GPUI 窗口重放鼠标拖动，不需要任何曲库：

```sh
bash scripts/smoke-gpui-volume-linux.sh /absolute/path/to/meliora ./new-volume-result
```

需要 Xvfb、X11/XTest、xdotool、xwininfo、xauth、openssl、Python 3、ImageMagick 与 Tesseract。脚本新建结果目录和隔离 HOME，拒绝复用已有目录；在 800×620、默认缩放下先确认初始胶囊，再把按下和移动放进同一批 X11 事件。在松手之前截图记录保留 400 ms 时的读数，松手后再截图对照；运行环境无法打开虚拟图形时应标作未测。数字由截图裁剪后识别，结果目录保留原图、裁剪图、日志和数值，OCR 若识别失败不要当作应用失败。仅使用 ALSA null，不用于音频节奏或性能测量。

实测对照（Debian 13、软件 Vulkan，2026-12-22 北京时间）：

| PR #11 精确版本 | 开始 | 保持按下 | 松手后 |
|---|---:|---:|---:|
| `c90b611e50fd6ff31eab1f66b11589b99b6d8089` | 100 | 87 | 36 |
| `048fa03e34b001dc56fe333e93e75d805eae894b`，3 次独立启动 | 100 | 36 | 36 |

修订版完整 Linux 应用已链接并运行，ELF SHA-256 `ab929af4179368b45920a975b9330af6e7704a825864b7549ae5ae1b5a2b0591`，提取的 13 项逻辑测试通过。不声称量得 33 ms 端到端延迟、Windows 音量/视觉或音频硬件结果。

### Escape 焦点与取消回归（本地验证修正，非已合入代码）

2026-12-22 北京时间：PR #11 `f3e45108b574e5d729ddd7e4499d68e9a0b68ee5` 本身完整应用构建报 E0593。15/15 提取逻辑测试通过，但 GPUI 的 `Context<T>::observe_keystrokes` 需要四参数并已经借出实体。只在未推送的本地副本修正了签名，且不再对已借出的实体执行二次更新（[审查中记录的三处精确改动](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/11#issuecomment-7931179040)）。**以下成功结果属于上述最小修正后的本地副本，不属于仍编译失败的原提交**。

- Debian 13 x64 / Rust 1.100.1：Linux 完整链接，ELF SHA-256 `c574078bd0ef928f2662933fbdd7a708d0a87ba0e2a5a70e4f4456455e3c86ca`；既有音量回归 `100 → 按住 36 → 松手 36` 两次通过。新增测试 `LF_SMOKE_SCENARIO=escape bash scripts/smoke-gpui-volume-linux.sh /absolute/path/to/meliora NEW_RESULT_DIR` 两次通过无子焦点悬停、切到 Tracks 后悬停、移出再进入。命令面板打开时 Escape 关闭面板而非抢走焦点（截图人工核对）；按下、快移、Escape 同一 XTest 批次，保持 400 ms 后胶囊关闭，放手重开仍为 87%，待发 36% 未重放。
- Windows GNU x64 / MinGW 14 POSIX：完整交叉链接，仍保留 AAC；临时 FDK 修正构建后恢复原头文件哈希。PE 232,782,759 字节 SHA-256 `2acc6fed61217f8b82d2b562bfe948c143f76b4b181ce88f1f75d2e5f7502a53`；导入 D3D11、DirectComposition、DirectWrite、MMDevice 等，未看到额外 MinGW 动态运行库导入。未实际启动 Windows、试播或分发。
- 为下一轮复核节省重复构建：从干净的固定上游 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4` 重放原 `0001` 和候选 `0002`，核对所有变化文件只能为以下七条，且**完整逐字节匹配**。若源文件或依赖锁有任何差异，不能把本轮构建或运行证据移给新提交。编译生成的 translations 文件不是输入修改，不提交。此记录不改变 PR 草稿或最终验收门。

```text
95b6f76e2c542de7d1555442040ba57fa15404e80ea65623957567b92870f774  crates/meliora-core/src/paths.rs
5250e21dcfa3f1c0e50ea13c79d9c708bbf3641d66d4a7fc853de943a9874f83  crates/meliora-settings/src/scan.rs
e50cd58a7678092491641a0d0db44a3718e7f9a6c5ecc6712a72fc4a00dbcc5e  src/main.rs
86b380699eda99fc18af1593ba827e763575abb479e7235e3dfa17de49b11f11  src/tray/windows.rs
9aa3303476e129371dc636bc87522474800c8f5e6483848ca2a391b89b904883  src/ui/app.rs
cc39fcb249647ed1fedf99a2e908f5aee45ea5ceba2a0f569c3e94cde1a4da91  src/ui/controls.rs
f82a070bab56706a0311e3e53b90dc9c869a43bfe5e6c9e99d3bb23a10098ea9  src/ui/controls/info_section.rs
5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2  Cargo.lock
```

另有 [Windows 依赖许可初始清点](meliora-preview-licensing.md)，供拟交付便携包核对。当前 Windows 硬件验证和分发许可门仍独立未完成。

## 2026-12-22 10:00 北京时间：浮岛正式合入开发主线

PR #11 head `a27735a705731d2dafc2979abbe7c7606a2dc37c` 的 0002 blob `701307d90e8ad77f1a297624d082b0b5cb29993a`、SHA-256 `08a8c38cd5b2b67c8e936bf2e14f31ce72a4c0ae986e419a3ecb7625323a3611`，配合原 0001，在 Dot 云端新目录独立重放、diff 检查和反向检查。恰好七个修改文件、无额外文件，以上八项指纹全部一致。因此上一轮最小修正副本的 Linux 完整链接、实际 GPUI 音量拖动/Escape 和 Windows GNU 完整交叉链接证据适用于此精确源码。非再次编译或 Windows 实机试播。无失败 CI 状态、无审查线程、白名单一致且无冲突；已合并 `476214a44555e4aedea28c388e6ae2c13861359f` 至 dot/rust-gpui。

`prepare-meliora-preview.sh NEW_DIRECTORY` 默认重放已验证的两个补丁；若要复现实验中“0001 only”的历史基线，用 `--baseline-only NEW_DIRECTORY`。默认生成源码 diff 与上述独立检验一致；基线仅四个修改文件，既存目录哨兵保留。实际 Windows 启动、音频、DPI、性能与许可分发门仍待验证。

## 播放详情 #12 的真实媒体验收夹具

运行 `python3 scripts/smoke-now-playing.py NEW_DIRECTORY`（Python 3 + FFmpeg/FFprobe 在 PATH，Windows 也可用 python 命令；本轮 Windows 未运行）。只生成原创合成波形、几何 PNG 封面和合成歌词，拒绝覆盖既有目录。仅选生成的 `library/` 扫描；不会访问旧播放器或个人媒体。三首真实 FLAC 均为 48 kHz 双声道 16 bit，分别 24/20/12 秒。

- 01：内嵌 512×512 PNG、长中文题名、UTF-8 KRC 明文逐字 1.0/2.0/3.0s，6.5/7.2/8.5s，16/18s（另放一条识别用 LRC 以验证 KRC 优先）。当前生成器还在 10.5 秒加入 Syn/th 连续短音节形成长音符、彩色 Emoji 与混排 CJK 的合成歌词以及独立翻译/罗马音流，用于真实光晕、辅助行布局与图集边界验收；原 PCM、封面及标签不改。
- 02：无封面、不同专辑、UTF-8 LRC 0.5/8.25/18s。切歌后旧封面和逐字高亮应清除。
- 03：另一内嵌 PNG、无歌词、不同专辑。快速 01→02→03→01 后只显示当前曲目真实内容，重返 01 应正常恢复逐字时序。

实际 Debian 13 / FFmpeg 7.1.6 双次生成：三首解码后字节数和 PCM SHA-256 全部匹配生成源；FFprobe 三首元数据/声道/频率、两张内嵌图尺寸/附图标志、02 无图均通过；两张 PNG 提取完整字节相等，双次输出 manifest 与全部六个库文件逐字节相同。既存目录拒绝覆盖、哨兵保留。下表为 3 首 **FFmpeg 解码校验**，不代表 Meliora 的曲库、歌词或 Windows 已实测。运行脚本输出 `verification.json` 记录工具链及文件指纹。

| track | PCM frames | PCM SHA-256 |
|---|---:|---|
| 01-karaoke.flac | 1152000 | `79002211123f72e7124a2e0bf9d0444f4b53dd3540a241bd92d757a7cc70de15` |
| 02-lines.flac | 960000 | `c86f7599a0e04347645a04ff393870694f279f5d498bbeb667aa6802655b1a05` |
| 03-no-lyrics.flac | 576000 | `7153e42dae792cbd72d82554a9babfffc6f33cb6d48fb1cdd3b876884895781b` |

下一轮用此库和真实 GPUI #12 页面检查封面占位、标签、时间定位、歌词逐字/逐行/无歌词、窗口尺寸和切歌清理。在实际应用中验证前，不能凭 FFmpeg 证明 Meliora 解码、显示或播放表现。

## 2026-12-22：详情页 #13 实码审查与共享交互修正

候选 PR `6463ced425fd812fa09a1476e71dbbb2f6759342` 重放/白名单/指纹通过、宿主模块 Rust 8/8；原始应用编译失败 E0425（缺失 Div/Stateful import）。仅补这两个 import 的未推送本地副本 Linux 链接通过，ELF SHA-256 `375388f34096a42725904f0411da2faa430ff7e9af34c780dda65c23637182a3`。仍有 23 项重复翻译定义，待作者修订。用实际 GPUI Xvfb + llvmpipe + PulseAudio 定时虚拟输出，真实扫描三首合成 FLAC，1100×710 与 800×620 显示长中文标题、内嵌封面、无图占位、真实 KRC/LRC/无歌词，实际切歌与 Escape 返回均有截图。图层圆角外露、详情进度在松手前提前 seek、33ms 内快移音量未实时跟进、逐字边界谓词失败均已提交 [PR 审查](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/13#issuecomment-7936088454)；逐字自然播放截图偶然收尾正常，不宣称 GUI 复现漏绘。

Dot 已把独立共享交互补丁 0004 合入开发主线（blob `e21f11cb031aec389e949b942382e5e990bf9b51`，SHA-256 `619e3f2236099609c333f2882ed498633e6b0c72e20c44ed870bd0e1614492b9`）；在干净固定上游默认准备后恰好八条修改路径、无额外文件。变更源码 SHA-256：

- `crates/meliora-ui-core/src/components/slider.rs`：`115e434d75086d9a3f47069f327108515a7a5f60f4666676e869ec708b95833d`
- `src/ui/controls.rs`：`dedc444b1f90414625064b01d1512c6b7e5f37dc948e3b5cd93ce1d06b6921d9`
- Cargo.lock 未改变，仍 `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2`；其他源文件保留原 0001/0002 指纹。

Debian 13 / Rust 1.100.1、Linux 完整链接（仅 0001/0002/0004）ELF SHA-256 `0833039407dca48e702ae69a227321a470216c8b9e1356e0133d669e5967054e`。实际 crate 单测 `cargo test --offline --locked --no-default-features -p meliora-ui-core --lib commit_policy_tests -j4` 3/3，109 个不相关测试过滤。另在叠加 0003 仅本地补 imports、将经典详情滑杆调用分别替换为新 API 后（非合并源码，ELF `7cb46580d2de4c76a4bd2e6f60186b978317bc26b0ac9de07e8ed76cae626c54`）实际截屏回归：

| 操作 | 初始实际值 | 按住预览 | 按住实际值 | 松手实际值 |
|---|---|---|---|---|
| 原 0003 详情暂停拖动 | 00:03 | 00:18 | 00:06（错误提前） | 00:18 |
| 原 0003 快速音量拖动 | 100% | 33% | 87%（错误滞后） | 33% |
| 0004 浮岛暂停拖动 | 00:00 | 00:18 | 00:00 | 00:18 |
| 0004 + 本地详情调用修正，暂停 | 00:18 | 00:04 | 00:18 | 00:04 |
| 0004 + 本地详情调用修正，播放 | 00:04 | 00:18 | 00:06（自然播放） | 00:18 |
| 0004 + 本地详情调用修正，快移音量 | 100% | 33% | 33% | 33% |

测试为真实应用的 UI 与软件端播放交互，不是音频接缝、Windows 实机、GPU 性能数据。共享进度滑杆采用曲目世代 id 与提交校验；旧默认节流行为不变。Windows 交叉链接在进行，详情 PR 保持草稿，不分发构建。

**共享滑杆 Windows GNU x64 交叉链接补验通过。** 仅重放 0001/0002/0004，不含 0003；Debian 13、Rust 1.100.1、MinGW GCC 14 POSIX，`cargo build --offline --locked --no-default-features --bin meliora --target x86_64-pc-windows-gnu -j1` 实际完整链接，12m54s。PE32+ AMD64，232,841,948 字节，SHA-256 `fa628df6deb59b694ee8b43ba7bd92f6ca55ec519566de02dbbcfc8ab53b8fdf`；静态导入含 D3D11、DirectComposition、DirectWrite、MMDevice、ICU 等系统 DLL，无 MinGW 运行库 DLL 导入。临时 FDK 冲突修正恢复并核对原头 SHA-256 `e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6`；Cargo.lock 未改，未减少编解码支持。未执行 Windows 程序，未分发；没有 GPU/CPU/内存/功耗或实际播放结论。上述已合入共享组件的交叉链接不能转用于仍待修改的 0003。

## 2026-12-22 · Windows GNU 构建工具与免安装便携模式

新增 [构建脚本](../scripts/build-meliora-preview-gnu.sh)，Linux x64 + 独立 `CARGO_HOME`、Rust 1.100.1 / MinGW POSIX、Windows Rust target、CMake。先按原锁文件准备两侧依赖，再运行：

```sh
cargo fetch --locked --target x86_64-unknown-linux-gnu --target x86_64-pc-windows-gnu
CARGO_HOME=/path/to/isolated-cache bash scripts/build-meliora-preview-gnu.sh /path/to/prepared-source NEW_OUTPUT dev
```

`release` 使用上游现有 opt-level/LTO/strip 配置；尚无该配置的链接或实机测量。本脚本硬核对上游 SHA、锁文件、拒绝 .env、现有输出目录、默认共享 Cargo 缓存和修改过的 FDK 头文件；以独立缓存锁、精确原始头 SHA、临时修改/退出恢复管理兼容性，不更改依赖算法。输出二进制哈希/体积/导入表/工具链/相对输入指纹/构建日志/FDK 恢复指纹；只用于开发核验、不自动上传。实际已完成构建脚本 dev 复测（0001/0002/0004，PE 232,841,948 字节，SHA-256 `8dcd801b029c2a43ce4214a1f17e775ef839e154d463be5c2978f59f28037d8a`）。真实误用测试：存在 .env 拒绝，目标既有哨兵保留；**故意模拟 Cargo 失败**（退出 42，非真实应用构建）验证独立缓存头恢复为原 SHA、无 PE 输出。哈希不声称逐字节可复现，不以文件体积推断运行内存。

### 便携配置 0005

`0005-portable-preview-profile.patch` 的 Git blob `295b724b033caebf49b1ed32c1d2c64a21f765ed`，SHA-256 `0ed0276efc56c1060a8cac66caafdb9573716d4df5ac590250ba372f2c8a60e9`。仅修改 `crates/meliora-core/src/paths.rs`（SHA `51412222d41c4e7a3fae1af13a2f4b52ae0729d37b38c7a423405166a0a1993c`）与 `src/main.rs`（SHA `f477289b87adbc550a3bba72df9d2e819f058b0a0b56a4cc8410061e222150be`）；锁文件不变，0003 未合入。新目录默认重放 0001/0002/0004/0005 的八条修改路径通过。便携 marker、独立目录、失效拒绝、普通路径不变的 [说明](../vendor-patches/meliora/README.md#便携配置补丁-00052026-12-22)；先保留老项目只读。

实际测试 Debian 13 / Rust 1.100.1：`cargo test --offline --locked --no-default-features -p meliora-core --lib paths::tests -j4` **8/8 通过**（新增 5，原 3）；完整应用 Linux 链接 ELF SHA-256 `d5b503b09524a14d1c34fd7832ebb0e7f3655ee2a90a5c9f32d6c4e8a11e1356`。

```sh
LF_X_TCP=1 bash scripts/smoke-portable-preview-linux.sh LINKED_LINUX_APP SYNTHETIC_LIBRARY NEW_RESULTS_DIRECTORY
```

（TCP 仅隔离云端测试环境，使用独立认证 cookie；常规 Linux 不需 LF_X_TCP。）实测 GPUI 1000×660、Xvfb/llvmpipe，ALSA null（仅路径和 UI 测试）：
- 便携目录无配置首启记录扫描路径为空，SQLite 0 曲目；在可执行文件旁产生 `ListenFreeNextPreview-data/data/library.db`、`.../logs/meliora.log`。
- 测试退出后只显式导入三首合成 FLAC，同目录重启读取真实标签与两张封面，SQLite 3 曲目；普通 ListenFree 预览配置、旧 Meliora/Hummingbird 标记、Music 标记和外部日志标记的目录/文件摘要全部逐字节不变（快照 SHA `3671478fdee87973f0c2eaafef45aa710757926160ed0ed9932ff70fd809a24d`）。坏 marker 实际启动失败、不回落普通配置，标记仍保持。
- 未验证 Windows 实机、WASAPI、DPI、性能或分发。实际 Windows GNU x64 交叉链接通过，PE 232,861,625 字节，SHA-256 `15bf40aa57a7147c43167c95b599de2d9c81a296c938f7154eff5a7011048b86`，MinGW GCC14 POSIX，Rust 1.100.1，FDK 源恢复原 SHA。无降画质、禁用格式或修改旧用户数据。

构建工具最终复测（带 0005）成功生成 PE（232,861,625 字节，SHA-256 `9a791dfb787693737556c2365e0fc8695e3c6bd9cd72d8963e317ef5a9bcf5af`）及同目录精确 `ListenFreeNext.portable` marker（SHA-256 `e7dc399639ac0ff7a3720762b4e84ac8b78c7fd8d1fca65a8bb5b23545e7de60`，跟真实 Linux 便携测试的标记逐字节一致）；FDK 头原样恢复。构建脚本没有预创建数据目录，普通安装无 marker 路径仍保持。未执行 Windows 二进制、未分发、未发布。

## 2026-12-22：PR #13 经典播放详情集成通过

精确 head `84ba94bd778da57b1d1777e1afdcb42a8b01e0cb`；0003 blob `c5d3c117d621322e0d27bf4b7306ba1f85cd5d86`、SHA-256 `1178f21be326673537c24c1a2108bafc89404657d10c40a7db2098bf11bebeff`；最新 0001/0002/0004/0005 加 0003 完整实际构建，与默认脚本新顺序重放的 11 个修改文件全部 SHA 匹配，未改 Cargo.lock。三条详情文件指纹：
- `src/ui/immersive.rs`：`b47bc1d73d257ed0fdacb50effad1d1666d14d835c673229558a5ffd242d7464`
- `src/ui/lyrics.rs`：`da56590d23ee00b5b712238c3812f0e167027af12f1810ac92d4f24ec49a6037`
- `src/ui/immersive/listenfree_layout.rs`：`068ea0e4038641a6088990c5bf1d63fe96591c82af2b294603685f9d1fbbdcb1`

Debian 13 / Rust 1.100.1 原样完整 Linux 应用链接（无本地修正）ELF SHA-256 `6d8b23163040e502375f3bc2f0a75412cd1dbf6a367944f190eeea1847785e74`，未报告新增重复翻译定义；独立宿主模块测试 9/9 包括前后跳转/逐字 3950→4000ms，间奏内不重绘。实际 GPUI Xvfb/llvmpipe、1100×710 与 800×620、独立 Pulse 定时虚拟端，三首 FLAC：
- 暂停实际 00:01，按住到预览 00:18，仍 00:01；松手实际 00:18。快速音量 100→按住33→松手33。旧曲拖动中 Ctrl+Left 切换第二首，按住新曲实际 00:00→松手 00:01 自然推进，无旧定位回放。
- 实际两张圆角封面、无封面占位、真实元数据弹层、KRC/LRC 与无歌词切换及快速返回、收藏状态与浮岛/曲库同步（Liked Songs 1 track）、队列入口、窄窗以及 Escape。KRC 末字正常进入 4 秒边界后截图像素区域与 5 秒间奏相同（570→856→856 个 RGB 各通道 >225 像素，仅对该裁剪图的数值，不是性能或字体质量指标）。
- Windows GNU x64 原样完整链接（37.67s 为已缓存的增量构建时间，非启动性能），PE 234,112,995 字节，SHA-256 `f51003f10f0a99a18b56615519c8d650cdfb225e90d32eeaa1fa5075d1eda6eb`，便携 marker 已生成，FDK 头恢复原 SHA，锁文件不变。

无失败 CI 状态、白名单与目标无冲突，Draft 的构建阻塞解除，经 Dot 审核合入 `933b67d57737485bcf9df3e73b91af64a6eaf461`，Issue #12 关闭。**未测 Windows 实机、最终视觉、GPU/CPU/内存/功耗，未分发。** 上游背景渲染仍可能在无图曲目残留上一首的背景（实际发现，前景封面/歌词正常）；作为背景/材质专项交给 Dot 修复，不把临时背景当最终视觉或豁免已定功能。完整记录：[PR 审查与结果](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/13#issuecomment-7936664296)。

## 2026-12-22：无封面背景回退与切歌竞态修复

补丁 0007（blob `49f2563a9b69e18a61be7e0ad7b9af8903591711`，SHA-256 `025f0616e4e2a522f75618d9c288b06d57bdaf7a5cfdfdcd2e02e3278211a842`）只修改 `src/ui/immersive.rs`（SHA-256 `5bbc715592736a960be4a5b139322416804c0b40911444e3fd847c70a3a3916b`）。本地文件确无封面时不再重复读取，其他临时失败最多重试三次；最终无封面淡出旧背景，减少动效配置立即清空。异步结果按图像键和曲目 epoch 核验，不允许迟到结果覆盖新曲目。未更改有封面时的采样及音频质量。

- 从实际源码抽取纯回退判定的独立 Rust 测试 2/2；Debian 13/Rust 1.100.1 完整 Linux 应用链接通过（`cargo build --offline --locked --no-default-features --bin meliora --target x86_64-unknown-linux-gnu -j4`，ELF SHA-256 `972b8541c277f106e3d8f3679ef365a61916a54c2555f2a7db8ba615c0cb161f`）。
- 实际 GPUI 1100×710、Xvfb/llvmpipe、隔离 Pulse 虚拟音频输出；用合成 FLAC A（有图）→B（无图）→C（另一图）→快速 B→A。修复前 B 停留两秒后背景裁剪 (470,275)–(700,500) RGB 均值 (40.60,31.96,14.18) 与 A 相同；修复后 B (1.00,1.00,1.56)，C (14.18,40.60,31.96)，快速返回 A 恢复 (40.60,31.96,14.18)。实际截图证明旧背景清除及有图恢复；这些不是性能/颜色质量分数。
- Windows GNU x64 dev 完整交叉链接通过（PE 234,113,934 字节，SHA-256 `3533cfab1927d2256f697ec8a81d1fb8c427e9acd22c9f0703cd33590136075c`），FDK 头恢复原 SHA，锁文件未改；新目录含空格重放 0001–0005、0007，实际构建的 11 个修改文件指纹全匹配。0006 为尚待审核的独立曲库任务 #14，不属于本轮源码。Windows 运行、实际声卡、165Hz 和功耗未验证；未分发。

## 2026-12-22：本地歌曲页 PR #15 首轮独立审查（尚未合入）

精确 head `bbe9bf348ad23377d6daf15415a9e5f6661d2d92`、0006 blob `fb7b441b078cbbd0e71c917a69eee522061e2c02` 与 SHA-256 `6c72be8526d90e6da532a4c1f8449f97c469c8545765e69bde9124ef1316d177` 核对；补丁白名单满足，0001–0005/0007 后重放 0006、正反向检查、diff check 通过，Cargo.lock 未改。Debian 13 / Rust1.100.1 直接测试实际 `listenfree_song_layout.rs` 8/8 通过。云端重启后恢复隔离工具链和依赖，精确未修改候选 `cargo check --locked --offline --no-default-features --bin meliora --target x86_64-unknown-linux-gnu -j4` **失败**（实际 E0505，`library_table.rs:1042:35`）。仅在隔离诊断副本中将 album Option 的移动延后、保留所有文本逻辑后，完整 check 成功；该诊断不是 AGY 精确 head，**不据此合并**。另有时长列重排后 resize 设置未参与实际尺寸的源码问题。[审查意见](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/15#issuecomment-7939095733)。

新增可用于真实曲库滚动验收的 `python3 scripts/smoke-local-songs-fixtures.py NEW_DIRECTORY --count 512`（FFmpeg / FFprobe）：生成 512 首独立文件名和标题/歌手/专辑标签的真实 FLAC，合成一秒 48kHz 正弦波音频，长中文标题与英文混排；按首/中/尾实测 FFprobe 原始标签及 FFmpeg 实际解码均 48,000 样本。两轮所有输出逐文件一致，manifest SHA-256 `5aa3c07720c4fdcd1267c12d867aa6b54abdf8004d90dbd0dae0105440cc2af3`；既有目录拒绝覆盖。仅用于后续实际曲库与虚拟列表测试，原样本未提交仓库。该结果不是已经实现界面滚动或 Windows 性能数据。

### 云端恢复与 GUI 独立诊断

本次重启后云端缓存不完整；新增 `bash scripts/bootstrap-meliora-debian13.sh NEW_TOOLCHAIN_DIRECTORY`（只限 Debian13/x64、目录无空白或冒号）。实际公开 Rust 官方 installer SHA 校验、125 个 Debian 固定快照软件包下载/无 root 解包、Rust 1.100.1 与 Windows GNU target 安装均完成。含空格的工具链目录会让 pkg-config 展开错误，故最终脚本前置拒绝；实际移到无空格目录后 Rust/CMake/ALSA/fontconfig/xkbcommon/Wayland/X11/PipeWire 探针通过，MinGW POSIX 编译链接测试 C 程序生成 AMD64 PE。拒绝含空格的根路径且不创建输出已复测；源代码路径和构建输出仍独立处理。此为工具链恢复验证，不是最终 Windows 应用构建。运行后按准备脚本重放固定源并 `cargo fetch --locked --target x86_64-unknown-linux-gnu --target x86_64-pc-windows-gnu`，无须安装到系统或修改权限。

仅包含第一项 E0505 最小修正的诊断副本，完整 Linux dev 链接通过，ELF SHA-256 `7605e89f0e77d26a28b124ba44f08f9346d8e986d542b9c7282b967056ea93a4`。实际 Xvfb/llvmpipe 运行 1000×660，便携模式首次扫描 0 曲，显式导入 512 合成短 FLAC + 3 带封面/歌词测试 FLAC，实际 515 曲入库，普通及外部标记保持，坏 marker 拒绝；截图显示歌曲数量、封面及两行元数据。随后实际单击第一首不播放、按 Enter 触发 GPUI 双重实体租约 panic（`Table::handle_song_key_down → TrackView on_select → table.read(cx)`）。该崩溃已由实际进程栈独立确认并向 AGY 提出第 3 项阻断修复；未合并，未以诊断修订替代精确 PR。未测 Windows 实机或运行性能。

进一步只在诊断副本把 Enter 的回调克隆稳定 ID 后通过 `cx.defer` 执行，完整 Linux dev 链接通过（ELF SHA-256 `162036840210165820d24d99a062a377115d124c56531842433d8c164f57ec56`）。同一实际 515 曲库、1000×660、llvmpipe/隔离 Pulse 虚拟端，真实操作单击选中无播放、Enter 播放首首合成有封面 FLAC（音频线程实际打开、提交样本、下一首预开）、暂停后 End 到第 515 行、Home 回到 1 行而曲目保持，连续滚动至约 79 行、队列关掉后常规宽度专辑列出现，正常退出且无 panic。验证所建议重入修复成立；不是 AGY 精确新提交、未验证时长调整，仍**禁止合入**当前 PR #15。未在 Windows 上执行，未声称实机帧时或功耗。

## 2026-12-22：PR #15 精确修订复测（Linux 已通过）

精确 head `cdf2e21d3198e5ea89481afc2c0f4d69056eedea`，0006 blob `30e8587e3fc2492d08bab38b1b0fc45acbc7aea8` / SHA-256 `64f8cfd42bf66069fc9310c207eb75e65f5e51e9dad72a85d185eb993f4e0b49`。仓库和上游文件白名单符合；固定基线 0001–0005/0007 后重放 0006，apply/check/reverse/diff 通过；按数字 0001–0007 在含空格的新目录重放，18 个实际构建源文件指纹匹配，原锁文件不变。简中预览文档的 immersive SHA 抄录多一位，实际值 `5bbc715592736a960be4a5b139322416804c0b40911444e3fd847c70a3a3916b`。Debian13/Rust1.100.1，7 文件 rustfmt 通过，实际逻辑 9/9，完整 Linux 原样 dev 链接通过，ELF SHA-256 `6069465dd3cf8e8fcb0e4bcb0087dabce92a35d4a94b92d539fe9fec005a1fa9`（新增 1 个未使用常量警告，不是错误）。无 E0505 编译错误及 Enter 双重租约 panic。

实际 GPUI Xvfb/llvmpipe（1000×660 与 1280×800），Pulse 虚拟输出，512 首合成短曲 + 3 首带真封面/歌词的合成曲，便携冷启动 0→显式导入 515 首，真实空歌曲页、封面/占位、CJK 标签、哨兵不变（SHA `3671478fdee87973f0c2eaafef45aa710757926160ed0ed9932ff70fd809a24d`），坏 marker 拒绝。
- 单击只选中，Enter 实际打开 `03-no-lyrics.flac` 并提交 PCM、预开下一首；暂停后 End 515→Home 1 原播放曲目不变。60 次滚轮事件真实滚动，关闭队列跨断点正常显示专辑；标题排序两次后 Enter 仍播原选中的曲目，双击 `01-karaoke.flac`、独立 hover 播放 `02-lines.flac`，收藏 1 首并与侧栏/浮岛同步。下一首真实插入 A，队列 515→516，右键菜单仍可用。
- 实际将 Length 从末列拖到 Album 前，拖宽 74→171.00146；表头与行位置同步；退出后 app_data.json 保存 `column_order=[title,length,album]`、Length=171.00146 和标题降序，重启后紧凑与常规布局保持。缩至最小宽度的既知钳制保留；没有用拖动改变旧播放状态或误播。
- 实际 515 歌曲页滚动探针（同一 Linux dev、软件渲染且同时在进行 Windows 编译，不作延迟/功耗对比）：60s 时窗帧探针为 0，静止至约96s 后发送60次滚轮；120s 汇总 37 次窗口 draw，table-item render 289 次，约 7.8 次/窗口 draw。这是实际绘制归属计数，证明没有每次 draw 重建515首的列表；不是 Windows 165Hz、GPU/CPU 性能或帧时结论。
- 简中 locale 实际运行显示新增 count 和组合表头仍为英文 fallback，后续 Dot 补齐。Core/在线服务、最终材质及 Windows 实机尚未验证。

可复跑实际歌曲页回归（用于 0006 已应用的构建）：将 `smoke-local-songs-fixtures.py --count 512` 的 library 与 `smoke-now-playing.py` 的 3 首合成 FLAC + 歌词复制到一个新的测试目录；执行 `bash scripts/smoke-local-songs-linux.sh LINKED_LINUX_PREVIEW COMBINED_SYNTHETIC_LIBRARY NEW_RESULTS_DIR`（云端根免安装时设置本地 ALSA_PLUGIN_DIR、VK_ICD_FILENAMES、LF_X_TCP=1、不同的显示号及 Pulse 端口）。脚本基于上述精确候选实际完整复跑退出 0：首启 0 曲、导入515、哨兵不变、坏 marker 拒绝、四次实际打开顺序 C/C/A/B、下一首插入 A、列宽 171.00146/顺序 title,length,album/标题降序落盘并重启。输出真实截图和日志；坐标绑定当前 1000×660 布局，未来有意改版需同步调整；视觉截图仍需人工核对。不用于 Windows 实机、性能或最终材质结论。

**Windows GNU x64 门完成与合并（16:18 北京时间）**：同一精确候选冷缓存单任务 dev 完整链接 12m37s（构建耗时，不是播放或启动性能），AMD64 PE 236,672,539 字节，SHA-256 `063f875ed571a55a8eaba13ef41d34229c0adbea1ae3a311b7ea9833ab4354eb`；便携 marker SHA 与既定标记相同，FDK 头恢复原 SHA，18 个构建源指纹与全部重放逐字节相同。检查 PE 导入表无 MinGW libgcc/libstdc++/libwinpthread 动态模块条目（仅静态检查，不能证明目标 Windows 的系统 DLL 可用）。未执行 Windows，未分发。无失败 CI 状态/运行，按最新精确 head squash 到 `3b5aba3d7d4cbed5feeb06252567b964f271b9ab`，#14 关闭，默认源码准备脚本现按 0001–0007 顺序。 [独立审查](https://github.com/Tabris-Ayanami/ListenFree-Next/pull/15#issuecomment-7942996761)。
