# Windows x64 本地播放器 · 独立构建与初次验收

当前目标是完整本地播放器，不等待真实在线源、全量后续页面、液态玻璃深度优化或 165Hz 才交付首版。最终质量与性能目标不降低。在获准的 Windows 主机上操作隔离便携包，保留可复核证据。当前桌面交互验收暂缓，请先看[交接文档](antigravity-handoff.md)中的静音测试步骤。历史云端记录仅供对照。

## 构建（MSVC 首选）

1. 在 Windows x64 安装 Git、Rustup、CMake、Visual Studio 2026 或兼容的 MSVC C++ 生成工具（含 x64 工具及 Windows SDK）。已有环境无需重装。在 x64 Developer PowerShell 执行 `rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal` 和 `rustup target add x86_64-pc-windows-msvc --toolchain 1.100.1-x86_64-pc-windows-msvc`。这些是用户自行执行的先决条件，不由 Dot 安装或改权限。
2. 在 `ListenFree-Next-local` 的 `codex/local-next` 工作树操作，旧版 Qt 与 main 保持只读。使用 VS x64 Developer PowerShell，核实 `cl.exe`、`link.exe`、`cmake.exe` 与 Windows SDK `rc.exe` 的实际路径。工作区 `rust/listenfree`，无需重放旧产品补丁。不要复制旧 `.env`。
3. 在仓库根运行 `./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2`（在 x64 Developer PowerShell 中，不改变系统执行策略）。首次联网构建不要加 `-Offline`；如需离线构建，先在联网时从仓库根预取两个独立锁文件的依赖：

   ```powershell
   ./scripts/prepare-listenfree-gpui.ps1
   cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc --manifest-path rust/sourcehost/Cargo.toml
   cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc --manifest-path rust/listenfree/Cargo.toml
   ./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2 -Offline
   ```

   仅缓存播放器工作区不足以离线构建 SourceHost。低内存可 `-Jobs 1`；快速开发版 `-Profile dev`；需要单元测试加 `-RunTests`。
4. 脚本在成功链接后才生成全新便携目录，其中包括 `ListenFreeNext.exe`、同目录的 `listenfree-sourcehost.exe` 与 `listenfree-core.exe`、精确 `ListenFreeNext.portable` 标记、`BUILD.txt`（记录三份 EXE 的 SHA-256）及许可声明；不自动运行、不自动扫音乐、不上传、不发布。便携目录应整体保留；包含核心 EXE 不代表普通 UI 启动已默认分离进程；显式验收模式现在会自动启动或复用同目录核心，见 [独立核心验收](rust-playback-core.md#real-gui-connection-local-acceptance-mode)。开发构建不得重新分发，依赖和 AAC 等许可核对仍需完成。可自行双击播放器 EXE。

### 本地增量更新

普通 PowerShell 下构建脚本会尝试用 vswhere 自动载入 x64 工具链，优先使用对应 SDK 的 rc 和 fxc。保留 `rust/listenfree/target`。下列命令中的 `$bundle` 指向新构建目录，不指向用户正在使用的便携目录。

```powershell
python rust/sourcehost/tests/windows_sandbox_smoke.py "$bundle/listenfree-sourcehost.exe"
python scripts/test-windows-portable.py $bundle
python scripts/test-listenfree-core.py "$bundle/listenfree-core.exe" 2
python scripts/test-listenfree-core-autostart.py "$bundle/listenfree-core.exe"
python scripts/test-listenfree-core-endless.py "$bundle/listenfree-core.exe"
python scripts/test-listenfree-core-history.py "$bundle/listenfree-core.exe"
python scripts/test-windows-core-recovery.py $bundle
./scripts/update-listenfree-portable.ps1 -Bundle $bundle -DesktopShortcut
```

在后台验证独立核心时，可单独运行上述四个 `test-listenfree-core*` 脚本。Windows 下无尽模式和历史记录测试通过 psutil 等待测试进程完全退出。在测试进程内设置 `$env:LISTENFREE_TEST_SILENT='1'` 可用等时长静音 WAV 代替诊断音，仍走实际解码与输出设备。此模式只验播放状态、队列和历史，不验听感。

恢复测试依赖 psutil，在临时目录使用静音 WAV，强制结束测试专属进程。更新时关闭目标程序，脚本校验便携标记、三份程序的 SHA-256 和现有快捷方式。默认更新到 `%LOCALAPPDATA%\Programs\ListenFree Next`，原配置留在原位。输出的 `Previous` 目录可能包含本机配置与私人数据，仅供本机回退。打包只用干净构建产物。

传入第二个参数 `python scripts/test-windows-portable.py $bundle $oldBundle` 可从旧包建立隔离库，验证默认启动、24 个静音文件的扫描、异常退出、升级和曲目 ID 保留。首帧日志只用于判断渲染路径是否执行。光标不可用时无法验收真实交互。

用 `python scripts/measure-windows-tree.py artifacts/next-idle.csv $uiPid --seconds 120` 采集进程树私有工作集、私有提交与 CPU 时间。独立启动的已有核心要在 UI PID 后追加核心 PID。已发现的子进程在 UI 退出后继续采集，进程集合变化的区间不计 CPU。相同条件下给 Qt 换用独立 CSV 和 PID，按场景分别记录。短于采样周期的进程仍需 ETW 核对，绘制耗时也不能代替显示帧间隔。

## 最小本机冒烟验收（#28）

使用新便携目录与独立测试目录，不复制旧版配置、私人音乐或音源。仓库自带 [New-SmokeWave.ps1](../scripts/New-SmokeWave.ps1) 可生成三个低音量的诊断正弦波 WAV，不覆盖已存在文件：

```powershell
$smoke = Join-Path $env:TEMP ('ListenFreeNext-Smoke-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $smoke | Out-Null
./scripts/New-SmokeWave.ps1 -Path (Join-Path $smoke '01.wav') -Seconds 15 -Hz 330
./scripts/New-SmokeWave.ps1 -Path (Join-Path $smoke '02.wav') -Seconds 15 -Hz 440
./scripts/New-SmokeWave.ps1 -Path (Join-Path $smoke '03.wav') -Seconds 15 -Hz 550
```

1. 双击新便携播放器，确认首启 0 首，并且没有自动扫描用户音乐目录。
2. 只导入上述临时目录；确认曲库出现 3 首且可操作。
3. 双击第一首，确认 Windows 默认物理音频端点实际发声；测试暂停、拖动定位、下一首，并观察切换后的曲名和实际声音。
4. 正常退出后重启，确认曲库保留、播放状态符合当前原版设置。记录 `BUILD.txt` 中的源代码 SHA、实际观察结果及失败日志。

这是本地音乐的首轮快速验收，不表示完整界面、音频、性能或 SourceHost 隔离验收已通过；下列清单继续单独执行。

## 第一批五个视觉场景（仅一次导入）

如果本机已有 Python 和 FFmpeg/ffprobe，在同一新便携构建中一次生成并导入合成专用曲库。保留上面三个 WAV 作为最简音频输出诊断，不需要额外购买或安装任何工具才能做基本冒烟。两个仓库自带脚本在云端实际生成并验证了 3 首含不同封面/无封面和逐字/逐行歌词的 FLAC，加 48 首滚动填充 FLAC，共 51 首；未在用户 Windows 上执行以下 PowerShell。

```powershell
$visual = Join-Path $env:TEMP ('ListenFreeNext-Visual-' + [Guid]::NewGuid().ToString('N'))
python ./scripts/smoke-now-playing.py "$visual"
if ($LASTEXITCODE -ne 0) { throw 'Now Playing fixture generation failed' }
python ./scripts/smoke-local-songs-fixtures.py "${visual}-scroll" --count 48
if ($LASTEXITCODE -ne 0) { throw 'Scroll fixture generation failed' }
Copy-Item -Path (Join-Path "${visual}-scroll" 'library\*.flac') -Destination (Join-Path $visual 'library')
```

仅导入 `$visual\library`，在歌曲页播放标题以「合成测试」开头的 24 秒曲目（非对称嵌入封面、明文 KRC 真实定时，约 1.0、6.5、10.5、16.0 秒进入歌词）。滚动歌曲列表穿过浮岛，展开/收起浮岛，悬停并拖动音量胶囊，点击封面进出播放详情。逐一悬停/按压浮岛圆形键，核对原版 120ms 曲线、1.025/0.96 倍视觉缩放与抬升光影（布局和命中位置不抖动）；快速移入/移出、拖出释放、模式长按/取消，关闭动画后立即落位，滚轮快速增减音量不得丢步。在设置的「播放详情背景样式」选择「动态流转」，回到详情定位约 6 秒继续播放，观察词内扫光、浮动及自动滚动；10.5 秒的 Syn/th 连续英文音节、🔷 与中文长音符可对照光晕包络、清晰彩色字形和不同 DPI，并在原设置切换翻译/罗马音及辅助歌词顺序，再暂停确认背景和歌词动画停绘。手动切到 “Synthetic C · No lyrics” 检查新封面、环境色与无歌词状态；中间曲目验证无封面回退和仅逐行歌词。48 首 1 秒填充曲只用于滚动，不用于听音评估。记录 BUILD.txt 中 Source 及第一个失败场景；如方便保存一段本机短录像。无需个人音乐、真实账号、权限调整或性能采集；正式 165 Hz/Qt 同条件对照另测。

## 实机首版验收清单

- 空配置首次启动，不索引默认 Music 目录，不访问旧 ListenFree/Meliora 数据；这是全新 Next 便携配置，不是旧版升级路径，勿复制旧版 data 或账号资料；在 EXE 旁形成专属数据目录。若程序没有启动，保留错误及 logs，不删除旧数据。
- 用用户明确选中的独立测试文件夹导入 WAV、FLAC、MP3（AAC/Opus 同样核验）。首启 0 首 → 导入正确数量，曲名/艺术家/专辑/封面显示，真实曲库滚动、搜索排序、选中/双击/Enter 播放。
- Windows 默认实际音频端点发声；播放、暂停、拖动定位松手提交、实时音量、上首/下首、至少三首连续播放、设备切换后恢复。记录实际输出配置、采样率及异常；不要把虚拟 PCM 记录当 Windows 声卡验证。
- 侧栏展开/收起、中文导航、顶栏搜索/前进后退/主题/设置、浮岛控件顺序、详情展开收回、真实封面/无图回退、普通 LRC 与逐字 KRC/LX 时间（合成嵌入 LRC 重复同时间同文本只显示一次；不同同时间文本和后续重复保留；给当前无歌词的曲目补充同名 LRC、重扫后不切歌即更新，切歌与重启后仍可读）、队列定位当前/插队/清空；改变设置与窗口后退出重启，核对持久化和播放时钟。
- 窄/宽窗、Windows 11 2560×1600 165Hz、4K DPI 125%/150%/200% 实际调整窗口尺寸、最大化/还原与重启恢复、明暗主题截图；以 ListenFree 的布局及交互核对。记录失败和构建 SHA。性能测量在功能闭环稳定后按 validation.md 单独测，不以 Linux 软件渲染替代。

所有实际 Windows 运行、MSVC 首次构建、端点发声和硬件高刷验证尚待用户实机。已验证的早期 Linux 真应用和 Windows GNU x64 链接只能作为先前代码的证据，正式源码和新版 UI 另做回归。

## 2026-12-22 云端实际回归

正式源码首次完整 Linux 构建已通过；真实便携启动空库、明确导入 3 首合成 FLAC、原资料哨兵保持、坏 marker 拒绝。实际 GPUI 中文侧栏、歌曲列表、队列、播放控制和重启设置已运行；使用独立 PulseAudio 虚拟端点捕获非零 PCM，切换上一首；照片为软件渲染实际应用。按旧版 FloatingPlayer.qml:151–159 与 AppShell.qml:627、1353 纠正封面默认双击和悬停预览的差异：浮岛单击进入详情，Escape 返回，实际复测真封面与逐字歌词显示。其他 compact 行保留既有行为。没有重写已合格部分。QML 其余几何/响应差异由 #27 核对修正。此为云端功能回归，不是 Windows 声卡、硬件高刷或最终材质。正式源码 Windows GNU x64 dev 完整交叉链接已通过；与实际 Linux 回归的 694 源码/资源路径逐字节一致，生成 AMD64 PE 与便携标记，未禁用 AAC（FDK 临时兼容头已恢复原始 SHA）。MSVC 与本机实测待验收。此为开发构建验证，不是 Windows 已运行或公开分发许可。

交叉构建开发证据：PE SHA-256 `3395841ada16317ab671bc93ca870202203e06a8722ae838fc1620f22621070f`，237,065,236 bytes，MinGW GNU x64 dev。FDK 原始恢复 SHA-256 `e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6`。无本机听音、GPU、功耗或真实 165Hz 数据。

## 在线音源的独立 Windows 隔离开发验收（不阻塞本地首版）

进入 rust/sourcehost，在同一 Windows Developer PowerShell：
```powershell
cargo +1.100.1-x86_64-pc-windows-msvc build --locked --target x86_64-pc-windows-msvc
python tests/windows_sandbox_smoke.py target/x86_64-pc-windows-msvc/debug/listenfree-sourcehost.exe
```

此脚本只测试合成文件、回环 socket 与合成 QuickJS 协议，验证实际 LPAC/Job 隔离；
不加载私人音源，不开网络豁免，不变更 ACL，不需管理员。如果机器策略拒绝启动，
记录失败，不放宽系统限制，不启用真实音源。见 rust/sourcehost/README.md。

洛雪 HTTP 回调兼容验收：合成服务返回 404/429/500/503 时脚本可收到正常响应及状态描述、`bytes`、原始 Buffer 和 JSON/文本 body；`timeout: 0` 或负值使用现有 4 秒总预算，正值仍受 100–4000ms 限制。仍不向脚本暴露 Cookie/任意响应头，不增加 HTTP 方法、授权源站或跳转范围。

### 本地音源授权记录（仍未启用第三方脚本）

设置 → 音源只能导入本地 JS 为停用状态。使用合成文件确认 SHA-256，按“设置允许的源站”输入确切 HTTPS 源站（空格分隔），核对规范化后的列表，单独保存授权。重启后授权应保留，撤销后应消失；修改脚本内容需重新导入和重新授权。禁止通配符、路径、凭据、非标准端口、私网/回环目标，实际传输还会独立验证 DNS 和连接。此授权记录不表示第三方脚本已启用。首次实际启用仍需上述 Windows LPAC/Job 隔离完整验收、父进程生命周期和生产队列/媒体请求权限联动；不要使用私人脚本尝试绕过。

### 音源许可代次与撤销回归（仍不启用第三方 JS）
- 使用合成 JS 导入，保存确切 HTTPS 源站；新的授权记录包含独立随机代次。先撤销再保存完全相同源站时，旧授权对象和基于它的解析/媒体请求仍拒绝；改动文件字节也失效。旧数组格式仅供设置页显示，须先撤销再重新明确确认。
- 只用测试目录中的合成脚本，运行真实 SourceHost 父子 IPC、授权返回 URL、取消/超时、拒绝旧代次与跨 SHA 媒体请求。不得将真实用户脚本或 Cookie 上传到仓库。
- Windows 父进程提供确切随机 profile nonce，异常退出/取消时等待 wrapper 退出后尝试清理该随机 AppContainer profile；需本机重复实际 LPAC/Job 隔离和异常退出验收，检查无残留。进程/系统猝死恢复及已建立流的主动撤销仍待完整验收，不能据此启用第三方脚本。

### 原版应用内／全局快捷键（#71、#72）

- 在正式设置页核对两组原版五项及默认组合、不重复的组内冲突标红和定位；应用内录入时旧快捷键不得切歌/暂停。Esc 取消，× 清空，两个分组独立确认与重置，关闭和重启后实际绑定不丢失。
- 在播放授权本地测试文件时验证默认及重绑后的播放/暂停、前后切歌、F1 搜索入口、返回；长按不重复触发；禁用应用内分组、清空单项都应即时失效。
- Windows 全局组默认不注册。手动开启后，最小化或切换至其他应用，验证播放/暂停、前后切歌、每次音量 ±5%；持键不连发，同一键跨作用域在播放器前台只触发一项。用另一安全测试程序占用组合键，验证注册失败提示且旧组不被破坏；禁用后系统可重新注册同键。重启、重绑、清空、退出和失败回滚均须真实测试。
- 核对不同物理键盘布局、OEM 标点、小键盘、媒体键及高 DPI；GPUI 当前输入适配与 Windows 全局虚拟键映射在实际机器上仍需交叉核验。云端 Linux 截图和 Windows GNU 链接不等同于本节通过。

### 原版连续滑块（#73、#74）

- 设置 → 外观 → 歌词字号：首次 28 px，按下/拖动即时变化，滚轮按原步长，端点 16/48 px，释放不额外跳值。关闭设置/正常退出/重启后仍保留。用含真实逐字与辅助行的合成歌词，对比主歌词、逐字和辅助行在最小/默认/最大尺寸下换行、点击定位和滚动，无文字裁切、重叠或旧测量缓存。
- 浅/深主题和窄窗显示轨道、handle 与右侧数值；无全局背景后端时，原两项背景滑块在原位置明确禁用。待背景控制器接通后核对 AutoCover 动态默认、其他背景默认、Color 禁用、遮罩值和真实全窗图层。

### 原版恢复播放位置（#66）

- 导入三首隔离测试文件，切换第二首、定位到 20 秒以上、暂停、正常退出。默认开启「恢复播放位置」应保留队列/当前项及该位置，启动自动播放关闭时实际无声；关闭恢复再退出重启，队列与当前项不变，位置归零。
- 开启恢复与启动自动播放，在暂停时定位到中段并退出。重启须从该段开始实际发声、无开头音频泄漏；再切换/定位并退出检查当前项相符。用隔离测试配置校验不同槽位、无效时长、文件移动或删除的安全回退。不要修改私人旧播放器配置。
- 现有正常退出和 300 秒崩溃检查点，不保证强制终止前最后一秒；真实在线身份跨 URL 刷新后恢复位置尚未完成。

#### 原版歌词显示偏好（#75）

准备自有或合法测试音频与独立 LRC/KRC；在歌曲中段暂停并打开播放详情，设置「外观／歌词」依次验收左/居中/右对齐（包括逐字换行和辅助翻译）、居中/偏上/偏下锚点、当前行强调的播放/暂停/关闭行为、滚轮浏览约 5 秒返回以及点击行定位。1000×660、800×600 间调整尺寸后检查当前行重新定位和每条视觉行单独对齐；退出再启动检查原设置持久化。「模糊非当前歌词」和「弹性滚动」已接到正式经典详情及侧栏歌词：切换开关确认非焦点文字是真 GPU 内容模糊（背景保持不变），焦点行逐渐清晰、普通滚轮保持失焦、触控板/连续拖动暂时恢复清晰，弹性开关只控制跟随滚动，界面动画关闭应立即定位。紧接两次切行/定位后检查速度连续性、切歌清理、退出重启及外观备份恢复。原版首尾半屏留白使用实际歌词视口测量值，分别在首行/末行以及窗口调整后验证中心锚点，确认留白点击不改变播放位置。Windows D3D11 的部分区域模糊、GPU 耗时和留白视觉仍需实机验收，逐行错峰已接入，实机核对切行、间距与滚轮恢复。

逐字歌词扫光：侧栏及经典详情的真实定时词使用原版半字宽平滑空间遮罩（不是整词均匀变亮）、按原曲线向上浮动，不改变字形原始排布。普通字形/子像素/彩色字形复用现有纹理图集；帧时钟由 decoder 实际位置校正，最多外推 250ms，暂停/隐藏/关界面动画时不续跑，拖动进度或点击歌词后按实际时间重新同步。合成中英混排、Emoji 和长停顿测试应观察当前字内部颜色梯度、完成词保持颜色、暂停/切歌/拖回的位置、字号 16/28/48 与 125%/150%/200% DPI 下是否有切边。scripts/test-gpui-glyph-sweep-linux.sh 实际 WGPU Vulkan 渲染路径（云端 llvmpipe 软件适配器）已核对单色、子像素和彩色字形扫光像素；不是实际 Windows 界面或物理 GPU 测速。逐行动画已改为各行独立弹簧目标，根据原版 50 ms 递减错峰，行距/圆角/内边距及辅助歌词间距恢复原版；需在实机核对快进、手动浏览、字号变化和缩小窗口时是否连续且不跳行。第一版真实字形局部光晕已集成，短音节与长音符按原版包络、长音符按字素错峰，光晕只出现在已扫亮区域且不会染入实字或相邻图集；Windows 实机检查光晕强度、边缘和暂停时是否停绘。长音符逐字几何扩张已接入：字素的连续缩放、中心向外位移和既有光晕共同变换，字形排布、字体大小与图集不变；请在 10.5 秒附近的合成中英混排和 Emoji 上检查无窜色、尺寸跳变或剪切，暂停/拖动后保持正确位置。云端真实 WGPU 图集邻域 0/255 对照像素一致，变换后的外侧/中心/右缘为 0/255/0；不等同 Windows 原生渲染及帧时验收。

### 原版歌曲播放行为（#66）

使用三首隔离测试文件，在原版设置 → 播放 → 歌曲播放行为验证两个原有值与默认「加入到队列」。空队列双击第一首应只入队一首；双击第二首增加至两首，重新选已有第一首不重复；第二首定位并暂停，反复双击同曲应续播而非重新打开。切换「切换到当前列表」后清空队列、点第二首，整个当前排序列表应入队且第二首正在播；用歌单、艺术家、专辑、过滤结果及重复歌曲核对列表上下文。打开随机播放时仍定位正确歌曲。重新启动后设置值与实际行为保持。显式播放全部、插队、入队不受歌曲播放行为设置影响。实际 WASAPI 端点、非 ASCII Windows 路径和两种行为下连续播放仍须本机验证。

### 原版随机播放历史（#66）

原版设置 → 播放 → 随机播放后清理历史，默认开启。开启随机列表循环后，关闭该开关，播放至本轮末尾和手动切下一首均须按原随机顺序回到首个可播项；上一首从首项回绕到末项也须保持顺序。再次开启后，在循环边界重新生成顺序，多首可播时不马上重播刚结束的同一条队列槽位。播放中切换开关不重新打开当前曲目；关闭时已可确定的回绕下一首允许真实预开，重新开启后不得挂上过期预备。重启验证原设置及实际队列状态。使用合成或用户本地授权的测试文件；不得把 Windows GNU 链接当作本机 WASAPI 测试。

### 原版专辑拼窗组件的历史验证 (#80 / #82)
历史独立正式 GPUI 组件按固定原版 AlbumMosaicPage.qml 与 album_mosaic_model.h 实现，导出并编译进入 Rust 正式工程；尚未接入正常专辑路由或 appearance.albumLayout（Grid 保留，原版默认 Flow 与 Mosaic 设置均不能假装可用）。Dot 对 88f1b53b 的修订重新核验快照与选择令牌；真实 GPUI 受控本地验收宿主暴露拖动释放被当作点击，已修复并复测。独立模型 18/18；Linux Rust 1.100.1 / Xvfb llvmpipe, 24 个合成专辑 / 34 个实际解码 FLAC，封面及无封面回退、展开/收回、拖拽取消点击、滚轮、800×600/1000×660 窗口、右键菜单、实际播放全部和曲目双击已验证；虚拟 Pulse 捕获非零 PCM。1400×900 隐藏区域软件渲染异常仍需实机排查；宿主侧菜单层级、全窗玻璃及真实破坏性操作确认必须完成后才可将 Mosaic 设置启用。临时验收宿主没有作为产品入口提交，不发布执行文件，Windows 实机仍待验收。


### 正式专辑布局与拼窗入口（#85；轮转组件 #87）

固定原版 SettingsPage.qml:848、AppShell.qml:130–149、807–848、AlbumMosaicPage.qml、SongRow.qml。原版设置「外观 → 专辑页样式」仍只有按原顺序的轮转（Flow，原始默认值）、网格（Grid）、拼窗（Mosaic）；已实装 Grid、Mosaic、Flow 的真实切换及持久化。Flow 在原 #87 受控几何与交互上接真实曲库、整张卡片的 GPU 透视以及封面垂直翻转与三段淡出，原默认值不变。Windows 需核对两侧 ±28° 透视、倒影方向与渐隐、滚轮/点击/键盘、进入真实专辑后返回、过滤与重启独立轮转位置，至少 800×600 / 1400×900 / 2560×1600。GPU 投影不经过模糊和半分辨率下采样，复用已有隔离纹理及局部清除；Windows D3D11 原生效果与资源占用待实机检验。原版搜索专辑默认使用网格的规则不在本任务改动范围。没有新增任何设置项。

Flow 详情转场验收（原版 AppShell.qml:579–625,1410–1489，CollectionPage.qml:41–54,129–173）：点击已选中央卡片（或 Enter），同一专辑封面与玻璃框向真实详情槽位连续扩展；优雅 360ms／明快 259ms，详情文字在进度 25% 后渐入，前景保持清晰。收回应重走源卡位置，返回同一个轮转实体，不能重绘两张飞行封面或丢失筛选/选中位置。中心卡、移动框与正式详情采用同一实时 GPU 光学材质；侧向透视卡保留其现有材质，不声称隔离层中存在真实底图采样。验收深浅主题、无封面、同名不同专辑、窗口/队列宽度变化、窄屏封面滚出视口后退出、减少动效、快速转到其他路由；无有效目标时直接落位，不能飞到错误专辑。关闭手势、鼠标与键盘应无穿透。以上为待本机视觉验收步骤，不是 Windows 实际性能结论。

正式拼窗接入 SQLite 实际专辑 ID 与曲目 ID、可见快照代次及每次选择令牌。原版 title + artist 拼接筛选；换筛选关闭旧详情并将两轴复位，页面切换只在会话中记住位置，沉浸页覆盖墙并阻断输入。拖拽/滚轮、展开/收回及尺寸变化时以原版公式重新定位选中专辑，避免收缩窗口后关闭键超出可见范围。保留播放全部、曲目双击、收藏、下一首、入队/歌单、编辑信息、文件定位的实际后端。原版从资料库移除已接通确认式索引移除：文件及当前队列不变、自动扫描不复入、显式重扫恢复索引而非已删的歌单引用；磁盘删除保留原位置且仍明确不可用，避免未经安全确认的破坏性操作；本地下载按钮依原版可见但禁用。上下文菜单使用独立覆盖层，不被浮岛遮挡。

Windows 本机验收：导入合法本地测试曲目（含同名不同艺人、缺封面），设置 Flow→Grid→Mosaic，再切回 Flow，检查重启保留所选布局。800×600、1000×660、1400×900 分别验证拖动、展开、收缩窗口后可关闭、滚轮、筛选同名专辑、切换到其他页面后返回位置、播放详情打开/收回、右键跨浮岛层级。播放全部、双击、下一首、收藏/入队/歌单、修改隔离测试文件标签后立即刷新详情及浮岛。核验真实 WASAPI、连续切歌、CPU/GPU/内存与 165Hz；不要将云端 Linux 虚拟 Pulse 或 GNU 交叉链接当成 Windows 实机证据。拼窗侧栏和未聚焦搜索框采用 GPUI 的真实 backdrop blur（原版 AppShell.qml 的 12/24 逻辑像素、原版侧栏 tint 与搜索框 tint），从已绘制的墙面采样；云端 WGPU 实际截图确认覆盖在侧栏后的封面/文字被模糊，而不是重绘第二份封面。GPUI 固定版本包含 WGPU 和 DirectX BackdropFilters 路径。完整液态玻璃的折射、噪声和统一高性能材质仍待接入，不声称已达到最终视觉。

云端正式程序（Linux Debian 13 / Rust 1.100.1 / GPUI 固定版本、Xvfb 软件渲染）实际扫描 29 个合成诊断 FLAC、24 个专辑，包含两张同名不同艺人专辑与无内嵌封面的专辑。实际设置切换、禁用项、正常退出重启进入拼窗，800×600 缩窗后详情重新居中且关闭键可点、1000×660 真实封面及筛选、拖动后切换页面再返回墙面位置不变（主内容像素相同）通过；1400×900 时与此前 GPUI 云端软件渲染问题一致，底部出现黑色区域，故大窗实机表现仍待 Windows 验收。实际播放全部、双击后正确曲目入队并播放、插入下一首、收藏、加入真实歌单、编辑隔离音频标签后详情和浮岛刷新；800×600 播放测试虚拟 Pulse 端采集 479856 个 s16le 样本，其中 233472 个非零；接入真实背景模糊后最终程序重新播放，采集 477376 个 s16le 样本，其中 231422 个非零，缩窗后详情仍正确居中；解码预打开的下一首确实被接续。未测物理设备无缝间隔，不宣称零间隔。暂停并保持界面静止时，随后完整 30 秒日志区间主窗口渲染帧为 0；这仅是云端软件环境的静止重绘验证，不是 Windows 功耗或高刷吞吐结论。独立几何 19/19，完整正式 Linux 程序构建和根回归通过；原版默认布局、同名专辑真实数据库查询及禁用选项键盘导航的独立回归通过。最终 Windows GNU x64 完整链接生成 AMD64 PE32+，未在 Windows 上运行；FDK 临时兼容头文件已恢复，Windows MSVC、WASAPI 和实际 GPU 帧时仍待本机验收。

### 原版五种播放模式与无尽队列（#66）
严格按原版 SettingsPage.qml:783/AppTheme.qml/RoundIconButton.qml/PortableSession 接通列表循环、随机、单曲循环、无尽、播完当前停止；现有设置项完全保留，无新增选项。浮岛与经典播放详情共用确认后的模式；实测短按循环、700ms 长按进度环与切换、移出取消、设置联动和正常重启。Linux GPUI 真实 34 首诊断 FLAC：单曲循环末尾自然重复且手动下一首从末项回到首项；列表循环自然回绕，随机进入真实洗牌队列；StopAfterCurrent 在队列仍有其他曲目时自然停止、手动下一首和停止后播放原选中曲目均正确，重启保留模式。Endless 实际曲库从 1→2→3 首，自动 EOF 与手动下一首均挂接真实提前打开的后续流；从 Endless 切到 StopAfterCurrent 后原队列仍为 3 首，EOF 停止未追加旧候选。异步请求按代次取消、一个文件检查批次上限，设置回声不会篡改核心模式；虚拟 Pulse 捕获 89,332/89,354 非零 s16le 样本。云端完整根/播放/设置回归 327/170/40 通过（7/2/0 忽略项），未把软件渲染或虚拟音频当作 Windows、硬件或性能验收。

Windows GNU x64 完整交叉链接通过（锁版本保持、AAC 兼容头临时修改后恢复）；PE AMD64 SHA-256 `0102602d2e3481bf6528e8de024ad7a5998e1316df44d9f3e6ec6f01af6f617e`，不代表 Windows MSVC 或物理 WASAPI 运行。

#### 原版播放错误自动跳过（#66）

仅在隔离配置与临时诊断文件目录中测试（绝不要损坏用户个人音乐）：准备连续六项损坏或缺失的本地音频路径及其后一个有效 WAV，进行实际队列播放。默认开启时每次失败后约 600ms 尝试下一项，五次失败停止并通知，不自动打开第六项。关闭设置后，实际失败一次即停；正常退出再启动应保持关闭。重新开启后手动重试到有效音频，应有实际 WASAPI 输出、正常进度，不跳往其他队列条目。失败等待期间暂停、手动切歌或改设置不得被迟到的切歌覆盖。云 Linux 已完成真实程序操作及虚拟 PCM 测试；不得将此视为 Windows 物理输出证据。

### 原版基本设置显示卡片（#88 / #90）
按 SettingsPage.qml:584–715、SegmentedTabBar.qml、SettingsSwitch.qml、AppTheme.qml 逐组件接入正式设置页，不新增/删除键和档位。实际开关保留 original ui.motionEnabled 语义，关闭时节奏行隐藏、搜索命中时保留禁用。Elegant/Bright 保留原版档位，正式迁移的浮岛、详情与弹窗按原版节奏系数；60/90/120 Hz 与用户明确授权的「无上限」（默认 60）已接正式 GPUI 动画请求与歌词跟随滚动的限帧调度。它只限制动画帧请求，不修改显示器、音频核心时钟或输入/窗口尺寸变化/必要布局重绘。详见 #94。

本机验收：打开基本 → 显示设置，鼠标关闭动画且确保从已启用状态立即落位、节奏行收起，重启后保持关闭；打开应用动画，焦点 Enter/Space 切换时不启动暂停中的歌曲，键盘与鼠标状态一致。核对 900×600、640×420 容器滚动、深浅主题和中英文文字对齐，刷新率说明不能被挤掉。切换优雅／明快核对已迁移动效的节奏；实际点击 60/90/120/无上限按钮应立即切换动画限帧并重启保留，见本页后续无上限验收。Windows 165Hz 屏上逐档验证浮岛连续过渡、歌词滚动、输入拖动与播放不受阻；应分别测量动画请求和实际帧时间，而非把上限当作实测刷新率。云端正式 Linux GPUI 实际深/浅主题、900×600/640×420、开关 On/Off 与重启持久化、Enter/Space 独立激活均已验证；修正实测发现的说明行裁切和全局 Space 键与播放器冲突。独立模型 8/8、正式 Linux 构建与根回归通过；最终 Windows GNU x64 完整链接 AMD64 PE32+，未在 Windows 上运行。Windows MSVC/实际高刷及功耗依旧待实机，不把原版 60/90/120 档当作新增 165Hz 承诺。

### 播放详情高刷 GPU 流动与原版弹窗玻璃

外观 → 播放详情背景样式 → 动态流转。先在 Windows 高级显示确认目标屏幕为 2560×1600、165 Hz。在同一合法本地测试曲目中依次切换 60/90/120 Hz 与无上限，进入详情观察背景移动、逐字歌词和滚动，暂停、暂停时拖动定位、恢复、快速退出/进入以及关闭应用动画。色场以已确认播放位置为锚点，最多向前估算 350 ms；只在可见详情且播放/封面过渡期间请求 GPUI 动画帧，停播/暂停/无新音频位置/关闭动效/退出详情停止请求；不会修改音频时钟、歌词字级时间或显示器设置。静止背景只有一张程序化色场 GPU quad，封面色彩交叉淡入时仅上下两张，消除中点双淡出暗闪；经典歌词/进度使用真实视图缓存，输入、窗口 resize、播放和歌词变更仍按原逻辑失效。真实 Windows 165 Hz 显示器请观察四档运动，并对比同一动态流转场景的 60 与无上限（日志 cap_hz=Some(60) / None）；重启核对持久化，暂停应停止动态背景，再恢复原先选择。另核验非详情、暂停、减少动效状态的资源回落；云端虚拟显示不代表目标屏幕。

外观 → 自选颜色 → 选择颜色及快捷键 → 恢复默认快捷键确认框，按原版 ColorPickerPopup.qml / AlertDialog.qml 的尺寸、边框、色板、文本、键盘和取消流程，使用共享 GPU 实时采样、磨砂扩散与折射光学材质的高保护 Sheet。深浅主题、色板选择实时保存、数值页及 Esc 关闭应正常；确认框取消不得改变快捷键。云端实际 WGPU 程序上述场景已运行，Windows D3D11 实机仍待验收。

### 原版输出设备与设备断开后暂停

在设置 → 播放 → 音频输出选择「系统默认」或真实耳机/声卡端点（原版 outputDeviceId），播放合法本地合成 WAV/FLAC，核对实际声音路由而不是仅观察设置标签；播放、暂停中分别切换端点，核验仍是当前曲与队列。拔掉明确选中的非默认端点，开启「设备断开时暂停」应保留曲目/队列并暂停，恢复时回退系统默认；关闭该开关则应恢复输出，系统默认端点变更不被误判为用户指定设备断开。重启及独立后台核心模式复查选择、缺失端点回退、音量和真实音频。Windows WASAPI 物理端点/蓝牙拔插、实际切换间隔及功耗仍需本机测量。未擅自新增设备设置。

### 原版任务栏播放进度（#95）

原版 `SettingsPage.qml:807`、`src/qmlbridge/settings_schema.h:510`、`src/app/platform_settings.cpp:129–134,272–282`：设置 → 播放 → 音频输出 → 任务栏显示播放进度，默认开启。实际 Windows `ITaskbarList3` 仅针对主窗口：正常播放绿色、暂停黄色、停止/未知零时长/关闭开关隐藏，不改变浮岛时间轴。独立 COM 工作线程消费最新值而不是堆积逐帧事件；普通播放时间按既有 250 ms 显示节奏去重，暂停定位保留毫秒位置，任务栏状态和端点立即更新。主窗口再次激活、系统 `TaskbarButtonCreated` 通知会重新提交当前状态；窗口销毁终止工作线程，COM 资源在同一线程释放。非 Windows 或 COM 初始化失败时，该原版行留在原位并明确不可用。

Windows 实机验收（不可用交叉构建代替）：在全新便携配置打开一首合法本地音频，播放到中间，检查任务栏实际绿色进度与浮岛同步；暂停应转黄且拖动定位后进度正确；恢复播放转绿；停止及关闭开关立刻隐藏，浮岛仍正常更新；重新开启立即恢复对应状态。换曲、正常退出重启（关闭值持久化）、最小化/托盘唤回、主窗口重建及 Explorer 重建任务栏后验证当前进度；关闭主窗口后不在任务栏残留。留意 Shell RPC 是否造成音频/界面阻塞。原版 QML 中没有额外颜色或频率设置，保持不添加。相关 API：[ITaskbarList3::SetProgressState](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-itaskbarlist3-setprogressstate)、[SetProgressValue](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-itaskbarlist3-setprogressvalue)。

云端 Linux Debian 13 / Rust 1.100.1 正式 GPUI 实际运行：空白隔离便携配置 900×600 设置页面，原版任务栏行在「音频输出」第四项且显示「当前系统不可用」；点击灰显开关后该行像素完全相同、退出后 `show_taskbar_progress` 仍为 true，未产生虚假功能。独立任务栏状态和显示节奏回归 3/3，根回归 354 通过/7 忽略，设置 crate 回归 42/42（包含默认/关闭/序列化往返）。Windows 实际任务栏和声卡等仍必须按上述实机步骤验收。

同一正式源树 Windows GNU x64 全量开发构建已链接通过；未启动该 PE，未测 Windows MSVC、Shell 显示、物理音频或硬件 GPU。实际 Windows 验收状态仍为待测。没有分发执行文件。

### 原版全局字体（#98）

设置 → 基本 → 语言与启动 → 字体：依据固定 `SettingsPage.qml:58–60,296–303,577`、`AppShell.qml:262–267`、`settings_schema.h:465`。默认 `SystemDefault`，通过 GPUI 原生系统 UI 字体别名应用；从真实 `PlatformTextSystem::all_font_names` 枚举当前平台字体族，首次需要时缓存目录，不引入额外下载字体。已迁移页面的局部硬编码 YaHei 替代原 AppTheme 全局字体的做法已取消，窗口外的 tooltip 和桌面歌词使用同一设置；现有字重/字号/排版/文本断行设置与明确独立技术字体保留。选择新族立即刷新全部窗口，GPUI 缓存文本样式变化时失效，不要求重启；选择列表以键盘 Home/End/方向键和滚轮定位，重开定位所选项，停在静止状态时不持续请求帧。已保存族在其他机器缺失时显示系统默认，不伪造可用字体、不静默迁移原设置。

云端实际 GPUI 1000×660 主窗与 900×600 设置窗口：在空白隔离便携配置选真实 Bodoni Moda、Noto Serif CJK SC，主窗/设置/浮岛拉丁及中文（CJK 族）确实即时变更；正常退出重启 Noto Serif CJK SC，主窗标题像素精确匹配。菜单长列表 End/Home 自动滚动，重开定位 Noto Serif CJK SC，Home+Enter 恢复系统默认；隔离配置模拟缺失字体时实际主窗标题像素与默认相同，设置显示系统默认，保留原存储值。Linux 根回归/UI-core/设置 crate 通过。Windows 实机请验证 Windows Fonts 已安装族、简体中文和英文、选择显示/控件对齐、不同字重及文本省略、主窗/设置/详情/浮岛/工具提示、重启与缺失字体回退（100/125/150% DPI 及 2560×1600），确认未发生字形方框。Linux 渲染结果不是 Windows DirectWrite 实机证据。

同一正式源树 Windows GNU x64 全量开发构建已链接通过；未测 Windows 字体实际名单、DirectWrite/字体 fallback、GPU、物理音频及高刷。未分发执行文件。

### 原版全局纯色背景（#93、#100）
- 外观→背景类型→自选颜色：默认 #c8bad9，显示原版取色器，验证调色盘、HEX/RGB、透明度、拖动与外部点击/ESC 收起；背景颜色应实时应用于主窗口，独立播放详情和设置主题不改变。
- 原遮罩透明度 0/50/100%，滑动与保存重启测试；验证深浅主画布文字清晰、Color 模式模糊度明确禁用，切回 AutoCover 默认背景回退时隐藏取色行。其他未接通背景模式应显示待接入且不可选择。
- 在本机不同 DPI、窗口大小与 165 Hz 下独立测量颜色过渡和静止重绘；不以云端合成或 Windows 交叉链接冒充实机验收。

### 原版设置备份与恢复（#101）

在全新独立便携配置中验收（勿使用个人账号或真实源脚本备份测试）：基本设置关闭应用动画，在「备份与恢复」点击导出，保留基本分类，选择一个尚不存在的本地 JSON 文件，确认原 `ListenFree.Settings` version 1 中 `ui.motionEnabled=false`。恢复基本分类默认并确认实际动画开关开启；先切换外观模式为深色，再导入备份，确认预览有 4 个基本设置、确认前没有变化，应用后动画关闭而深色主题不变。退出重启复核。尝试导入无效 JSON、取消、空选、以及选择同名已存在导出文件：不应修改配置或覆盖原文件。合成的陌生令牌、音乐目录、路径和未知键必须忽略，不显示在预览、也不创建目录。窄窗 640×420 检查导入预览和底部确认可滚动到达。原本机路径两个设置仍原位待接入；Linux 无系统文件选择服务时的实际本机绝对路径回退已验证，Windows 原生文件选择和实际 NTFS 文件写入仍须本机验证。不得将 Linux 软件渲染或 Windows GNU 链接当成 Windows 实机结论。

### 授权在线与本地混合队列（#16）

先执行上述 Windows SourceHost LPAC/Job 隔离开发验收，并使用独立便携配置、无私人信息的合成 JS 与自己可合法访问的诊断 PCM 媒体服务；不使用真实账号 Cookie 或上传用户音源。仅在明确授权且选中源后点原「重新连接」，确认真实初始化与 musicUrl/音质声明。未连接、撤销、切换代次或缺少声明时，搜索/集合动作不能使用旧授权；明确验证成功后再操作歌曲行播放图标／双击、右键立即播放／下一首／入队。检查混合队列本地→在线→本地、提前打开、定位、取消、切歌、重启；磁盘队列记录只能保留稳定标识与必要歌曲元数据，不得保留媒体签名 URL。暂停时撤销或切换源并回到主窗后应停止且不能从旧缓存续播，重新选择相同脚本的旧队列代次仍拒绝。关闭自动播放时重启不应该解析网络媒体。原设置「在线播放音质」保持 FLAC / 320k / 128k（三档默认 FLAC），更改后下次解析按真实声明回退，不重开当前歌曲。涉及真实 Windows 连续播放、撤销后音频停止时间、隔离关闭与退出清理均需独立记录；不得使用 Linux 的合成回环媒体测试或 Windows GNU 交叉链接替代。

### 原版账号与 B 站目录（2026-12-25）

正式账号页保留原 QML 的两条登录/登出行以及默认关闭的 B 站音源开关。Windows 独立便携配置中，先观察未登录；只在本人本机明确输入合法 Cookie 时提交（脱敏输入、用户主动粘贴、保存后清空）。网易云使用原版 WEAPI 请求封装，B 站使用固定 nav 接口；请求失败不能显示已登录，成功才保存当前 Windows 用户 DPAPI 密文。切换账号页面或关闭窗口期间，旧请求不得写入凭据；关闭 B 站音源后旧搜索结果和请求清理。账号页再次打开时重新验证，登出删除当前便携配置内对应密文。请勿在截图、日志、Issue、PR 或聊天中粘贴真实 Cookie，也不需要把凭据交给 Dot。

不含真实账号的 Windows 测试：先依照构建脚本准备固定 GPUI 源码，然后在 `rust/listenfree` 执行 `cargo test --locked -p meliora-core --features online_sources dpapi_is_encrypted_scoped_and_removable`，仅使用测试创建的合成凭据并检查同用户读取、跨 provider 拒绝、删除。B 站开关打开后发现页搜索仅出现「歌曲/歌单」，单 P 视频是歌曲，按 P 序排列的多 P 是一个歌单（不是专辑）；同一页两类结果共享 120 秒纯元数据缓存，登录/登出退役旧缓存。目录查询不访问播放 URL；独立授权播放链路见下方本机验收步骤。云端仅运行匿名公开元数据，无实际用户账号 Cookie；Windows DPAPI、真实账户验证及 UI Runtime 待此本机验收，不能以 Linux 或 GNU 交叉链接替代。

### 本地和在线统一收藏／歌单

在独立便携配置中导入合法本地诊断音乐，发现页搜索可公开查询的目录曲目（仅元数据），通过原版收藏和添加到歌单菜单同时加入两种曲目。在「喜欢的歌曲」和新建歌单核对曲目总数、时长、首曲封面、排序、双向拖动重排、侧栏拖放去重、移除及正常退出重启后的持久化。未授权源时仍可收藏；单独播放本地歌曲应正常，在线播放、将在线曲目拖入播放队列、整张含未授权曲目的歌单播放应明确拒绝而不影响现有队列。按上面授权 SourceHost 流程接通自己有权播放的诊断媒体后，再测试混合歌单完整播放、浮岛／详情收藏同步及切歌。在线条目仅存目录身份和展示信息，不存签名媒体 URL、Cookie 或音源脚本；M3U 目前仅支持本地文件，混合歌单不会静默导出残缺列表。本机 Windows 实际音频、源授权与 GPU 运行仍需验收。

### 收起态封面旋转

本地导入一首自有或合成的非对称封面音频。正常播放后收起浮岛，校验圆封面约 30 秒一周、原版三键及点击区域不变；暂停前后角度不变、恢复从原角度继续。点击旋转封面进入详情，返回后恢复圆封面；展开时封面回正并停止旋转。关闭应用动画后重启，播放收起态仍为静止圆封面；无封面曲目不应持续请求旋转帧。测试 Windows 100/125/150% DPI、60/90/120／无上限动画档及最小化资源回落。云端已完成真实 WGPU 交互及像素对照，Windows 实际 D3D11/HLSL 与功耗仍待本机。

### 发现页搜索历史

按原版 PortableSession（search.history）规则，在发现页依次明确提交三个关键词（其中一个重复），应按最新使用顺序去重且最多二十条；粘贴 HTTP(S) 链接不进入历史，网易云／酷我精确域名只切换对应搜索来源。正常退出重启后，既有历史胶囊可重新发起实际搜索并前移；点击「清除」后退出重启不应恢复旧条目。搜索词仅保存在独立本地 SQLite 配置，不进入设置备份、日志或仓库。

发现/搜索顶部输入：原版 AppShell.qml 1128–1220 的 180ms 输入防抖、最多八条真实目录建议、210/244px 搜索胶囊、36px 行高及 3.2/.78 高度弹簧、140ms 行淡入。验证酷我/网易云建议、上下键高亮、回车和鼠标选择发起正式搜索、Esc/点击外部收起、快速换词不显示过期结果、缩窗与减少动效；只有正式提交才记入历史。B 站原版没有建议接口，其他未接通的目录来源不伪造建议。云端实际酷我/网易云均返回建议，但网易云正式搜索的当前目录响应仍可能不支持，勿将建议成功当成完整播放能力。

### B 站播放（账号授权、混合队列）

在独立便携配置中仅由本人本机启用原版 B 站音源开关并登录合法账户；不要向 Dot 发送 Cookie。选择自己有权访问的音频内容，测试发现页单 P 歌曲、多 P 歌单的播放全部、下一首、入队、收藏及本地→B 站→本地连续播放。按原三档音质请求服务实际提供的 AAC 或 FLAC DASH 音频，不绕过服务拒绝或预览限制。拖动进度、暂停恢复、切歌预加载后检查声音与元数据；B 站无原生歌词且未显式匹配时应如实为空，不生成伪歌词；已匹配的授权歌词见下方专门验收项。关闭音源或登出必须让正在播放／预加载的旧授权停止且不能从旧队列复活，重新开启后显式选曲才可生成新授权。核对队列仅保存 BV/CID、无秘密的授权代次和展示数据，不包含 Cookie、签名媒体 URL 或媒体缓存。独立核心协议 v2，换用新版本前正常退出旧核心；本机独立核心不需要 UI 提供 Cookie。

云端可复现实测使用两秒合成诊断正弦信号，FFmpeg `-frag_duration 500000 -movflags empty_moov+frag_keyframe+default_base_moof+global_sidx` 生成 AAC / FLAC-in-MP4 音频，设置 `LISTENFREE_TEST_BILI_FMP4` 为自己生成的文件后执行 `cargo test --locked -p meliora-core --features online_sources synthetic_bili_fragmented_mp4_decodes_over_http_range -- --ignored --nocapture`。测试通过本机 loopback HTTP Range、预读和正式音频解码链验证，不访问第三方音乐或真实账号。Windows 真实 DPAPI、服务返回、WASAPI 声音、GPU 和 165Hz 另行验收。

### 原版曲库页内搜索（歌曲／专辑／艺术家）

基准 AppShell.qml:200、358–432、1130–1210 / LibraryPage.qml:96–107、492–495。头部直接输入本页关键词，按原版 trim + 大小写不敏感子串立即更新；歌曲匹配标题、显示歌手、专辑，专辑（含拼贴）与艺术家只匹配标题／名称。当前排序和播放列表的稳定曲目 ID 与用户看到的筛选快照一致。逐页输入不同条件，回退、移到另一页再返回、清空条件并检查行数、过滤前后选中和滚动位置；原设置关闭滚动记忆后不恢复旧偏移。建议仅标题／名称、最多八条去重，焦点 210→244px、上下键、回车、点击、Esc 与外部关闭、16px 空结果提示。F1 聚焦当前曲库搜索；已存在的 Ctrl+F / Ctrl+P 全库搜索仍可使用。所有查询是本地曲库，未将搜索内容发送至第三方。详情页的原版筛选联动另行完善。


### 独立播放核心：无尽曲库续播

使用 [独立核心实机验收](rust-playback-core.md#real-gui-connection-local-acceptance-mode)
的既有 `LISTENFREE_CORE_PROFILE` 与 local 模式。在独立便携测试配置中导入至少两首合成诊断曲目，
单首播放，长按原播放模式按钮选择「无尽」。正常退出界面而不是显式关闭核心，等待自然 EOF，
观察下一首继续发声；重开 UI 后应仍连接同一核心、显示自动追加的真实曲库曲目和时长。
再次切换「播完当前停止」应取消后续候选；重启核心保留模式与队列但不自行开播。
旧的独立 `serve` 诊断核心没有曲库绑定，需要先按文档显式关闭，再启动新版 GUI。
本路径只读该便携配置的实际 SQLite 曲库，不迁移、不修改库记录、不读取其他账号或未经授权网络媒体。
云端已通过真实核心/虚拟音频断开续播、代次取消、重连与持久化验收；Windows WASAPI 和实机仍需独立验证。

### Independent listening-history acceptance

After testing the independent core's catalog-backed Endless mode, run
`python scripts/test-listenfree-core-history.py <absolute-listenfree-core.exe>`
with a real default Windows audio endpoint. This isolated portable-profile
test exercises playback without a GUI viewer, paused seeking, next-track
identity, metadata and explicit core shutdown flushing. Also attach/reopen the
formal GUI during playback and ensure its existing history page shows the
same records once (not duplicated by the mirror). Verify no history database
is created or migrated by an independent core with no GUI catalog.

For the optical island, move the mouse horizontally from the left cover to
the right controls over a scrolling high-contrast list. The upper bevel
highlight should follow smoothly, while text, shape and backdrop remain
stable. Move out to restore the fixed light; repeat while collapsed and
during cover-to-detail transition. Verify that reduced motion restores the
fixed light and the island stops requesting extra animation frames after
settling. The cloud software Vulkan regression exercises the production
shader; Windows physical D3D11 and interaction remain local acceptance.

For original motion rhythm, in General settings switch Elegant → Bright,
then repeatedly expand/collapse the island, hover the volume capsule,
enter/leave playback detail, collapse the sidebar and open an online
song menu. The same layout/easing and media clock must remain, with
decorative durations at the original rounded 72% ratio (e.g. 280→202ms,
720→518ms, 220→158ms). Switching back, disabling application motion and
restarting must restore the selected original behavior; export/import the
General category to test the original `ui.motionStyle` key. This is a
duration contract, not a measured Windows frame rate.

In the Windows independent-core acceptance mode, verify the original
“prevent system sleep during playback” setting using read-only
`powercfg /requests`: play a local diagnostic track, close the UI, then
pause/stop and toggle the existing preference after reconnecting. When
enabled and playing, only the core should own the original display/system
request (not a duplicate UI request); disabled, paused, stopped and an
explicit core shutdown must release it. No actual physical power request
or measured energy use is claimed by Linux tests or a GNU cross-link.

In independent-core acceptance mode, use the validated sibling GUI entry
with default close-to-tray enabled, global shortcuts and desktop lyrics
disabled, and no additional windows. Start a local diagnostic track and
close the main interface. Confirm the GUI process exits completely while the
core, audio output and exactly one Windows tray icon remain. From the detached
tray use Play/Pause, Previous, Next, and observe title/artist tooltip updates;
click the icon to reopen the GUI, close again, then use the native Settings
menu entry. Confirm the same queue/item/time and authorized source profile,
no second audio device, no second icon, and no new UI executable path.
Enable the original five global shortcuts with desktop lyrics disabled.
Close to tray; verify the GUI exits only after successful handoff, and use all
five shortcuts while the core plays. Reopen and confirm app-scope precedence,
capture/edit, and no duplicate global action. Reopen immediately during a
handoff and verify the GUI remains available. Registration conflicts or an
unconfirmed handoff must retain the GUI; desktop lyrics still prevent unload.
Close-to-tray disabled must
instead respect the original exit confirmation and stop the whole player.
Use tray **Quit** both with and without an attached GUI; verify the core's
process/endpoint/icon/session disappear after normal persistence and next
launch restores the paused queue/position. Test Explorer notification-area
recreation and reopen; a stale or unreachable connection must not stop a
replacement host. GNU cross-build cannot prove actual Windows shell icon,
window relay, notification recovery, hotkeys or physical output.

For the bound independent Windows core, verify system media transport
controls in the Windows media flyout before and after closing the UI:
play/pause, next/previous, seek, source/title/album and cover; reopen the
GUI and verify there is only one session. Switch tracks (including a track
without artwork), pause, stop and explicitly shut down the core. Confirm
the hidden session disappears after shutdown and that legacy-core fallback
continues to work while visible. GNU cross-link and mailbox tests do not
prove that the OS accepts the hidden HWND or dispatches actual media keys.

2026-12-26：用户明确批准「无上限」第四档。基本 → 显示设置中
保留 60/90/120 Hz，另有无上限。选择无上限后执行浮岛伸缩、
详情切换及歌词滚动（165Hz 目标显示器）；应用动画 cadence 日志应为
`cap_hz=None`，而不是 0 或 165 的模拟值。切回 60Hz 后应立即恢复限制，
退出重启及 General 分类备份导入保留所选项。测试窄 640×420 页面
控制按钮的两行布局、鼠标及键盘可操作；后台、静止与过热时的系统
节流仍保留。以实际 GPU/显示提交测量高刷，不将该档位当实测 FPS。

### 真实音源更新提示（私有验收）

使用独立便携测试配置和本人创建的合成 LX 脚本（禁止上传真实脚本、凭据、音乐）。脚本正常声明 lx.EVENT_NAMES.inited，并调用 lx.send(lx.EVENT_NAMES.updateAlert, { log: "Synthetic update", updateUrl: "https://example.com/release" })。

按真实原音源管理流程导入、核对摘要、权限及重新连接。默认勾选「允许更新弹窗」时显示主窗口原 460px 更新提示卡片，更新说明为纯文本，地址可见；关闭该复选框后保存并重启，音源播放链不变，更新提示不出现。重新开启并重新选择活跃代次后可正常提示；「稍后」去重，连续预解析不能重复弹窗。启用独立核心，关闭界面时收到通知，重新打开应显示仍属于当前代次的未读提示。切换或撤销音源后旧提示不得打开更新页；file:、javascript:、localhost、非 HTTPS 或带凭据的地址禁止打开。用户明确查看更新时只打开所展示的安全外部地址，不自动下载、运行或授权新脚本。真实 Windows SourceHost 隔离、弹窗渲染与托盘唤回需本机验证。

### 歌词简繁显示、旧版歌词与信息编辑匹配

在便携测试配置用自建 FLAC/MP3 及自编歌词（普通 LRC、原版
`[awlrc:...]` 三轨/四轨、带 `[kuwo:...]` 的已解码本地时间标签）。
测试外观 → 歌词设置「中文转换」关闭、转简、转繁与重启；
逐字时间轴、翻译、罗马音顺序、原歌词标签和 sidecar 均应保留，
只有主歌词及翻译显示文本发生转换。原版同名 LRC 优先、内嵌其次，
都没有时仍兼容 KRC。信息编辑器的歌词页「匹配歌词」应打开原版
弹窗；无授权或未重新连接的音源须明确显示不可用，不发媒体请求。
使用本人已授权且有权使用的合成测试源，验证网易云/酷我可用结果
陆续呈现、停止/重新搜索、预览、切换选项、使用此歌词（只填草稿）、
显式保存、重开及换歌/撤销授权时陈旧结果不可应用。其余原版歌词
来源、Now Playing 右键直接应用保存仍待接入。Linux 真实标签/sidecar
测试与 GNU 链接不能代替 Windows 原生 SourceHost 和真实视觉验收。

### 播放详情歌词显示菜单
在经典播放详情的歌词区（有逐字、纯文本或暂无歌词）右键，核对原版菜单区域不越界、居左/中/右、当前行偏上/中/下、字号重置为 28 及 A↓/A↑ 以 2 为步长且限 16–48。切换应立即影响歌词、同步设置页并在重启后保留。点击外部或 Esc 关闭菜单，不退出播放详情或改变播放状态。在线曲目已授权并重新连接后，歌词匹配可直接搜索、预览并显式保存至曲目的授权代次；核验切歌重访、重启重连、撤销源后不再展示旧授权结果。禁止用未授权真实歌曲做测试。本地 FLAC／MP3 直接匹配采用持久内嵌写入任务，解码器释放后处理；见本页后续专门验收。歌曲信息编辑器原独立草稿流程保留。

B 站已登录并开启来源、洛雪合法歌词源已明确授权并重新连接时，播放 B 站视频音频可以从详情页右键搜索匹配歌词，显式保存后切歌重访以及重启重连应恢复。按视频 BV+分 P cid、B 站账号授权代次与独立歌词源代次隔离，不会因同标题、换账号/注销或洛雪撤销后复用。不要使用无权限的媒体或歌词；无授权结果应保持空，不从 B 站自动抽取视频或字幕。

#### 本地歌曲详情直接匹配及内嵌写入
在独立便携配置中导入由自己拥有或合成的 FLAC、MP3，准备有／无同名 UTF-8 LRC 的样本。播放时在歌词区右键打开匹配，选择已授权、重新连接的歌词源，预览后「应用并保存」；显示应立即更新为已匹配歌词，提示内嵌任务等待解码释放，而非宣称标签已写完。保持播放不应中断或重启；当前／预加载的真实解码器持共享文件租约，写入只在独占租约下使用验证过的同目录临时文件原子替换。正常切至不同歌曲或停止后核对内嵌标签、有同名 LRC 时同步保存，重访与重启歌词一致。接受后立即退出 UI 时持久任务保留，下一次 UI 启动继续处理；不要在测试中实际损坏个人音乐。用隔离样本替换原文件或编辑 LRC 时，旧任务应拒写并通知，禁止强制覆盖。无原生匹配授权、只读或其他未支持安全标签格式仍如实提示。云端测试真实合成文件与 Linux 解码租约；Windows 实际共享锁、WASAPI 连续输出和播放器界面需本机验收。

### 专辑详情行内搜索（原版 CollectionPage）
进入正式本地专辑详情，顶部原搜索胶囊显示当前专辑名，输入曲名／显示歌手／专辑的连续子串（含跨字段、首尾空格、大小写），核验显示按原碟序筛选、最多八条曲名去重建议、无结果文案及清除恢复。单曲点击的播放上下文取当前可见曲目；原版整体播放／收藏仍针对完整专辑。相同详情路由类型记住查询但不同专辑的建议和名称隔离，返回/切页/同专辑定位不得串结果。验证滚动原逻辑位置在过滤后钳位、清除恢复、缩窗和 Escape。此为源码及合成模型验收，Windows 实际输入/渲染待验证。

艺术家详情同样使用实际头部行内搜索。筛选后从真实艺术家曲库重新构建可见专辑分组与网格索引（同名不同专辑保持不同 ID、无匹配分组不展示），封面回退取分组首个匹配歌曲，点击与键盘播放只使用可见曲目上下文；原版整体播放、收藏与标题仍使用完整艺术家。核对返回、跨艺术家共享原路由查询、各自建议隔离、清除恢复、滚动布局和无结果提示。

### 原版歌单详情筛选与稳定拖放

在本地歌单（含同名不同文件歌曲）或实际已保存的本地/在线混合歌单内，通过顶栏原版行内搜索输入曲名、歌手、专辑或跨字段子串，验证曲名建议、无结果提示、清除恢复、不同歌单共享原 `detail/playlist` 查询但名称/建议不串页。切换标题排序、艺术家排序、原自定义次序，核对双击、Enter、下一首/加入队列和菜单只使用屏上可见且稳定身份的条目；页头整体播放、随机播放、收藏/导出仍针对完整歌单。拖动匹配行至另一匹配行前后，清除筛选后核对未匹配歌曲相对顺序保持、同名曲目的实际条目未混淆、在线条目与本地条目同一序列。中途改查询、排序或刷新列表后旧拖动必须取消，不能写错条目或新增重复项。Windows 实际输入、滚动和音频仍待本机验收；云端验证使用合成元数据和真实 SQLite 事务。

在线专辑和歌单详情也使用同一原版局部查询逻辑。使用已获授权或合成目录数据，确认标题、艺人、专辑搜索立即作用于已加载列表，不发起全网搜索或跳到搜索页；跨本地/在线同类型详情共享查询，但名称和建议按实际集合隔离。点击歌曲标题、专辑、时长三列，按原版升序→降序→取消排序；同值维持来源顺序，清除查询后保留排序，切回默认恢复来源次序。单曲操作使用当前可见次序，完整播放/随机播放仍要求完整且授权的原集合。部分加载仍显示已加载数量。输入期间切页、返回、结果到达、账号注销时不得恢复过期菜单/结果。此处云端验证基于程序模型与合成目录，Windows 实际输入和真实授权服务需本机确认。

### 艺术家详情真实封面背景与粘性标题

固定旧版 ArtistBackdrop.qml、ArtworkBackground.qml、artwork-palette.frag、artist-list-mask.frag：真实首曲本地封面（缺失时回退专辑封面或底色），512 宽高斯场（sigma = .085×宽）与原 20×20 中性色均值叠色、#60000000 黑遮罩。艺术家详情、粘性标题、列表遮罩共享同一实际纹理；滚动过折叠头部时在 heroHeight−28 至 heroHeight+7 形成原 smoothstep alpha 淡化，按物理像素取样窄带，避免额外全屏模糊或旧假独立渐变/分割线。导入有本机封面、无图及同名不同艺术家，核验缩放/滚动/快速切页、封面变更、按钮点击和空结果，确认不存在背景跳串或文本点击穿透。此模块仅为真实本地封面背景的正式实现，独立远程艺术家肖像/签名仍未接入，不当作 Apple Music 远程肖像已完成；Windows 实际视觉、GPU 帧时间和功耗需本机评估。

### 本地专辑/艺术家收藏（原版 CollectionService）

专辑与艺术家详情的心形控件按原版 `AppShell.qml:1988–2003` 与 `CollectionService::toggleSaved` 保存整个本地集合为“我的收藏”中的普通可编辑歌单快照（不批量增删“我喜欢的音乐”）。以真实本地 album/artist ID 关联新 SQLite 映射，输入筛选时仍使用完整集合，已保存歌单可重命名及编辑；同名已有歌单/另一集合不被覆盖，只有发生同名冲突才使用类别后缀。再次单击对应心形只移除关联快照，不删除文件或其他收藏；在我的收藏手动删除该快照后心形同步。升级后既有单曲收藏、手建歌单和播放队列不改；旧版 Rust 的逐曲批量喜欢并非原版专辑收藏行为，现恢复原版入口。实机验收：收藏/取消/重启、同名不同集合、筛选后的完整快照、新增/删除/重命名快照与单曲喜欢不相互影响。当前云端测试使用隔离 SQLite 合成曲库。

启动时聚焦搜索：原版 Other → 搜索与列表，默认关闭，启用后仅在新 UI 主窗口首次实际获得焦点、正式路由控件完成布局后触发；最小化启动、窗口短暂失焦、启动模态错误均不抢焦点，之后切页/托盘恢复不反复聚焦。设置重启持久化且由原版备份 Other 分类迁移。原版自定义聚焦搜索快捷键在歌曲/专辑/艺术家、本地/在线集合详情、我的收藏、在线搜索/目录与电台使用各自顶栏搜索；无行内搜索的页面仍使用原先独立跨库搜索。Ctrl+F/现有全局搜索行为不改。Windows 实机键盘与首次焦点仍待本机验收。

### 在线下载与后台界面卸载（12 月 26 日开发版）

- 在独立便携配置中核对顶栏下载图标、右侧 450px 玻璃抽屉，搜索／在线歌单／混合歌单／播放详情的规格弹窗，以及原设置页 1–6 并发、命名、同名策略、标签及独立歌词选项。禁用下载必须停止接受新任务，但允许已排任务结束；取消、清空记录不得删除已完成文件。
- 本机开发专用合成回环测试（包含真实 PCM 保存、MP3/FLAC 标签回读、断点关闭重开、拒绝错误范围和错误格式）：使用同一 MSVC 工具链，在 `rust/listenfree` 运行 `cargo +1.100.1-x86_64-pc-windows-msvc test --locked --features online_sources,listenfree_source_smoke -p meliora -p meliora-core --lib --bins download`。不要用 smoke feature 构建正常便携发布物。实际界面如需验证账号源，仅使用本人有权保存的自有或已授权音频；检查暂停、重启后重新连接并恢复、撤销授权后停止、同名跳过／重命名／覆盖、完成文件定位和对本次生成样本确认后移入回收站。原版「尝试其他音源」仍待独立授权接入，不应假成功。
- 独立核心模式下播放音频并开始下载，隐藏界面：下载中不得杀掉在途任务；结束／暂停并持久化后，如无桌面歌词、第二个窗口或其他既有阻塞，且全局快捷键已关闭或确认完成后台交接，已隐藏界面可卸载。用托盘立即重新打开，核验没有被过期卸载请求关闭，队列、进度及音频仍连续。云端未实测 Windows WASAPI、GPU、内存或功耗。

### 重复歌曲检查、索引合并与回收站

在隔离测试目录中生成一首 WAV，复制为不同名字；再生成相同时长、不同信号的 WAV。导入后从原版 设置 → 资料库 → 合并重复歌曲 → 检查 打开报告，核对按大小及完整 SHA-256 仅列出真正相同的文件、短路径保留建议、当前队列和歌单引用数，以及取消时不返回部分误导性结果。分析始终只读。确认原版「仅合并索引，保留文件」时，再次按文件身份、大小、修改时间和完整 SHA-256 校验，事务更新歌单（同歌单合并保留最早位置及混合在线曲目顺序）、歌词、收听历史、重复别名和持久重定向。队列每个实例 UID、原顺序、随机原序与撤销内容均保留，当前重复曲切至保留曲并恢复位置/播放暂停状态；跨进程重启可恢复未落盘的旧队列。用合成文件验证 changed-file 跳过、不同匹配歌词冲突保留、合并后重扫不重复出现、修改别名文件后可重新索引、旧核心版本拒绝执行、队列撤销。Windows 选「移入回收站并合并」时，仅在核心确认重定向且实际解码/预加载释放源文件后，重新验哈希并持有跨进程独占媒体写租约才调用系统回收站，不进行永久删除、不跟随网络或重定向路径；回收失败保留原文件并如实报告索引合并结果。云端 Linux 禁用原回收站选项，Windows Shell 实际回收需本机使用本次生成的隔离合成文件验收。禁止拿个人曲库验证删除。

### 原版播放详情「满溢」

外观 → 播放器样式选择「满溢」，重启确认保留；其背景固定为当前封面的模糊底图，不覆盖原来的经典背景偏好。播放同一首有封面的合成测试音乐，切换经典与满溢并通过浮岛进入/退出：核对 68% 窗宽的全高封面、右侧 64% 起点的歌词、真实 GPU 横向透明羽化、顶部标题及原窗口控制。鼠标进入底部 21px 显出控件，保持在固定 130px 内不隐藏，离开 650ms 后淡出；拖动进度和音量期间移出窗口并松开，确认按实际播放状态提交且后续自动隐藏。隐藏时 2px 进度线不可拖，打开时 6px、原胶囊把手与播放时间；测试上下曲、模式长按、音效、队列、音量滚轮、真实收藏/信息/授权下载、减弱动效、切歌和窗口缩放。经典和满溢均恢复原版 244px 星形锚定收藏菜单，标题下为实际可编辑歌单及新建入口；选择已包含该歌曲的歌单不得将它移除，新建时输入名称并原子加入该歌曲，重名提示并保留输入。核对边缘钳位、长列表滚动、Escape/点击外部关闭、本地与已授权在线目录条目的身份及重启持久化。原版评论按钮接通酷我和网易云只读评论，已知本地标签由用户打开评论后匹配网易云；B站等原版不提供评论接口的来源仍不承诺。Windows shader/165Hz 和整页画面须本地实测。云端使用 Mesa llvmpipe Vulkan 软件设备执行正式 WGSL：封面掩膜的全/半强度像素、原有普通图像/歌词扫色及玻璃边缘方向性均通过，非物理显卡性能。`scripts/test-gpui-glyph-sweep-linux.sh` 执行像素回归，`LISTENFREE_SHADER_VALIDATE_ONLY=1` 仅解析验证，不等价于 GPU 测试。


### 播放详情评论与歌词翻转

经典与满溢详情右侧由原版 280ms Y 轴翻转切换歌词/评论（减弱动效直接切换，翻转期间不发生错位点击）；核对 22px 玻璃卡、最新/最热、真实正文和回复、时间和点赞数、加载更多、重试、切歌及退出时取消查询。局部 GPU 投影仅在动效中使用，评论页可见后歌词逐字动画停止。头像仅使用原有验证过的公开图片 CDN，否则显示原版姓名首字占位。评论从固定 HTTPS 接口读取，没有发布评论、Cookie 转发或音频请求。本地匹配只在用户打开评论后使用标题/艺术家和时长（路径不发送）。云端无账号真实公开目录→评论请求：酷我返回 1 条、无下一页；网易云公开歌单的已声明歌曲返回 30 条、有下一页。本地歌曲的匹配算法已通过合成标签测试，真实本地标签的网易云搜索及账号状态仍需本机验证；未请求音频或保留评论正文。正式 WGSL 投影在 llvmpipe Vulkan 软件设备近边缘双向像素检查通过，Windows 原生 HLSL、画面与高刷仍待本机。

### 原版沉浸舞台与默认浮名歌词（第一版）

从播放详情的沉浸按钮进入全屏内容舞台（保持原窗口状态），用带合成逐字歌词、重复段落及中英文/emoji 的本地音频检查随机文章排版、横竖/旋转排版、镜头缩放和跳转、当前字印记、背景流转及暗幕。切歌、拖动进度、暂停、减弱动效与不同窗口尺寸必须立即对应真实播放位置；停止时不得串上首歌词。底部 26px 热区唤醒 125px 控制区域，默认 3 秒隐藏；拖动进度、打开设置或换源弹窗期间不隐藏，进度提交只在正常松开时生效。核对队列、返回详情、音效、上首/播放/下首、信息、窗口按钮顺序。沉浸设置中「浮名」、真实频谱/12px 贴边氛围灯、动态流转/模糊专辑和隐藏延迟已接入；频谱高度 40–240px，隐藏延迟 1–10 秒，持久化及原外观分类备份。追加「静止」「莫奈」「群唱」：核对原版静止前后诗句、莫奈彩色逐字与柔和失焦、群唱对话气泡和真实封面头像，点击可见字形定位到实际该行的时间；伴随原翻译开关与减弱动效；在线曲目信息以真实目录字段只读打开（不伪造文件属性，不显示临时媒体链接）。后续样式按下列分节逐步接入；MV 搜索/视频画面仍未实现，未接入项保持原选项并明确标记，不把替代显示冒充完整效果。歌词换源复用现有实际歌词匹配弹窗。云端验证是正式源码、软件 Vulkan/交叉构建；真实 Windows HLSL、整页画面、165Hz、功耗和显卡唤醒须本机体验。


### 原版智能过渡（本地与已授权在线同格式）
 
设置→播放→音质与播放错误→智能过渡，默认关闭。 可直接复用上文[第一批五个视觉场景](#第一批五个视觉场景仅一次导入)的同一次导入：播放队列仅保留 24 秒「合成测试」01-karaoke → 20 秒「合成第二曲」02-lines（不同专辑，同为 48 kHz 立体声），不加入 48 首一秒滚动填充曲，关闭随机和 ReplayGain。这两曲的自然/手动下一首及定位取消即可验证，无需新音频或真实账号。三份同一构建 EXE 一起使用并退出旧核心，普通启动不表示独立进程已启用，显式模式单独遵循[独立核心验收](rust-playback-core.md#real-gui-connection-local-acceptance-mode)。使用有明确不同专辑归属的本地测试曲：自然过渡最多 6 秒、准备完成后的手动下一曲最多 4 秒，声道布局/采样率不兼容、未知/连续专辑、直播、未授权链接、ReplayGain 开启时保守走普通播放。测试结尾持续低声、反相立体声、真实静音尾部、正常同专辑连续播放，切勿将弱音段误认作静音。跨曲时检查没有额外输出设备重启、下一首开始段不重复、拖动定位/修改队列/停止后不出现过期混音。切换 UI 到后台核心后再次打开，播放详情时间行的「混音」状态应对应真实解码重叠，暂停及减弱动效时不持续动画。已授权洛雪与 B 站正式 opaque 队列身份接入同一智能混音入口，复用唯一已预开的网络解码器，不额外下载尾部，不使用普通任意 HTTP 或被撤销的身份。自然过渡只采用解码器可靠实际时长，有明确连续专辑或同一 BV 分段、跨来源无法核对专辑时保守走普通播放器；本地和已授权在线混合队列可手动混音，准备未完成时立即普通切歌。授权撤销时立即停止提交混合 PCM、关闭包含被撤销来源的设备缓冲并取消准备，失败回退不得泄漏过期媒体。手动下一首和上一首现在共用原版 4 秒混音：尚未预备完成时保留 A 的实际输出，最多等待 2500ms；准备完成就立即进入同流混音，失败、超时或格式不兼容则按原正常切歌。播放光标和队列精确实例 ID 只在提交切换时改变，拖动进度、暂停、停止播放或替换队列取消等待；若已有「播放超过 5 秒先回到曲首」行为生效，仍优先。随机清除历史导致边界目标不可预知时保留原普通导航，不提前改变随机历史。合成 HTTP Range 实际 PCM 诊断中，44.1 kHz 手动混合 176400 帧、自然混合 264600 帧；每次已准备的切换只解析一次，撤销注入后不继续混音。此验证不等于真实账号、真实提供方或 Windows WASAPI 验收。云端通过实际本地 PCM 解码/同声道样本混合/虚拟设备采样；Windows 的 WASAPI 实际听感与 GPU 字形特效仍需本机。莫奈失焦采用真实完整字形 Gaussian GPU 采样（不是挖空的描边光晕），需检查高 DPI 下字形边缘与邻近图集隔离，混音字样使用局部白色对称扫光、不改变字形透明度。

### 原版流光、心象、云阶、倾诉、时计

沉浸设置中切换五种样式，在同一带合成逐字歌词的本地音频上检查：流光字形进入、升起和尾句消散；心象原 0.20em 字距、全字失焦、局部余辉和 1.04 倍残影；云阶按 UTF-16 长度选择 1/2/3 行，交错 10% 窗宽，当前行原 1px 底线；倾诉交替普通/斜体、−6° 字符角度与暖色；时计原 12.5° 步长、左侧 141 根刻度及节拍摆针。核对歌词时间、长句缩放、中英文和非正方形彩色 emoji、点击旋转字形真实定位、切歌与减弱动效、暂停后停止动画。旋转彩色字形使用 GPU 逆映射和真实原宽高裁剪，不用扭曲的四角贴图；原透明渐变、玻璃和其他文本路径不变。实际软件 Vulkan 验证不等同于 Windows 物理 GPU 画面或性能。回环、镜台、商籁与凝彩见下列验收分节。

### 原版回环

沉浸设置选择「回环」：真实封面 64px BGRA 色彩取样、24 色相相邻桶加权，忽略透明与低饱和边框；核对中性回退、切歌不串色。原椭圆半径 min(0.44×窗宽,560) 与 FFT 能量、−45° 轨道、逐字读头、前后深度与缩放、固定焦线、软/清晰字形叠加及点击真实字形定位均已经接入正式 UI。使用有逐字歌词和尚无逐字时间的本地合成测试曲检查播放/拖动/暂停/减弱动效；隐藏此样式且关闭其他可视化后不再占用其 FFT 订阅。实机视觉和高刷仍需本地核验。

### 原版镜台

进入沉浸歌词「镜台」：十三种原版镜头路径、平行运输的三维文字走廊、逐字定时的镜头读头和交接、前后深度、俯仰/偏航与残影。真实封面取色和播放 FFT 仅在可见使用阶段联动。粒子采用原版焊接球/箱/四面体/环表面及跨行避让，GPU 保留静态点阵，每帧只更新相机、时间、能量和阅读清晰区，不重新上传每粒子坐标。核对真实歌词、彩色非方形字形的仿射投影、远近柔焦、可见字形点击、相机边界连续性、拖动定位、暂停及减弱动效。正式 GPU 软件设备像素回归不是整页或物理 Windows 性能数据；MV 仍待接入。

### 原版商籁

选择「商籁」：检查 editorial column、type impact、fragment collage、tracking ribbon、mask reveal、poster blocks、quiet tableau 七种原版构图的组排版、主／次主字组大小、左右与纵横流式排列、画幅边缘标记及逐字入场。使用同一合成歌词切换不同标题、窗口尺寸，检查实际字形居中、长句、空白、点击定位、拖动进度和减弱动效。原生成程序的 2,100 组纯几何对照（800×600、1260×800、2560×1600；五种字组数量、二十个合成标题、七种构图）全部匹配 0.0001 误差内，正式回归保留其中 84 例；实际文本度量来自 GPUI，实机排版及帧时间仍待 Windows 验收。

### 原版凝彩（Tempera）

选择「凝彩」：原版 121 个构图按曲名／艺术家及歌词行确定，保留色块、海报、空间走廊、切孔、刻线、环形、圆点、斜纹及全部原版入场参数。布局使用每种构图自己的字体缩放和阅读区域；真实逐字时间、淡入、旋转、缩放、残影、歌词点击定位和减弱动效均接入。当前行的路径在 GPUI 预先细分成三角形并缓存，每帧只改变已有顶点位置和透明度，沿用原生 GPU 绘制；切歌、变更窗口尺寸和歌词行时重新生成对应构图。原版路径允许交叠并采用奇偶填充，需特别检查开孔、细线和圆形。独立原程序对照覆盖 121 构图、两种视口、四个合成种子和三个时间点，23,736 个绘制记录的顺序、包围盒、点数、颜色、线宽、透明度和动态变换误差均小于 0.0001。Windows 实机的整页画面、DPI、帧时间及功耗尚需验收；实际文字测量来自 GPUI，不能将纯几何对照等同截图一致。十三种沉浸歌词样式已连接正式界面，MV 搜索/视频仍待接入。

手动智能过渡补充验收：在 A/B/C 合成曲队列选中 B，B 进入播放后 5 秒内点击上一首，确认 B 在预备期间继续播放，待 A 准备后同流混音并准确切到 A（不得跳到 C）；验证下一首准备超时、拖动定位取消、切换模式、来源撤销、队列编辑、暂停、同路径多实例及不同采样格式的普通回退。Linux 正式引擎合成 PCM 的实测上一首混音超过三秒且切换后前四秒已消费，等待边界与取消回归通过；具体真实账号解析耗时和 Windows 输出听感仍由本机验收。

### 沉浸式本地 MV（Windows Media Foundation）

- 使用自己生成的静音 MP4 测试短片（例如两色画面，时间戳可读），不要提交个人视频。进入播放详情 → 沉浸式 → 换源 → 本地视频，选择普通视频文件；确认背景由封面切换为按窗口比例裁剪的真实视频，原歌词/播放控件保持原布局，音频仍由独立播放核心输出。
- 播放、暂停、向前/向后拖动进度、画面 ±0.5s 校准；暂停后确认画面停止、继续后对齐音频；切换歌曲确认旧画面清除。切换背景到模糊专辑或动态流转应停止解码，退出沉浸页、最小化/托盘隐藏后应归还解码器与旧纹理，恢复时从当前音频时间重新定位。
- 用系统不支持的编码、无视频轨或损坏文件测试：界面应保留封面背景并显示真实错误，不影响音乐输出。验证 Silent MP4、带有声音的视频均不会混入视频音轨；Windows 已安装的媒体组件决定实际可解码格式。观察任务管理器 CPU/GPU/内存/显存与 GPU 唤醒，不把云端交叉链接当作实际运行或性能成绩。
- 当前版本仅本地 MV。网易云/B 站在线 MV 搜索、自动匹配、授权流解析仍待接通；没有伪造自动匹配结果。当前 Windows 实现使用 Source Reader RGB32 转换与 GPUI GPU 贴图，不宣称视频解码零拷贝或硬件加速。

Optional reproducible native decoder smoke test (requires an already installed FFmpeg, no personal files): generate a 320×180, 30 fps synthetic red→blue video, e.g. `ffmpeg -f lavfi -i color=c=red:s=320x180:r=30:d=1 -f lavfi -i color=c=blue:s=320x180:r=30:d=2 -filter_complex '[0:v][1:v]concat=n=2:v=1:a=0[v]' -map '[v]' -c:v libx264 -pix_fmt yuv420p -an mv-fixture.mp4`. Set `$env:LISTENFREE_TEST_MV_PATH` to the absolute path and run `cargo test --locked --no-default-features --features online_sources reads_real_video_frames_and_seeks_without_audio_output -- --ignored --nocapture` from `rust/listenfree` on Windows. This checks actual red/blue decoded pixels, opaque alpha, dimensions and seek position. It does not replace the full visual and power tests above.

### 全局背景：原版「本地视频」静音循环（Windows）

- 设置 → 外观 → 背景类型 → 本地视频 → 选择视频。使用上面合成的红/蓝短片或自己的本地视频，确认原歌曲列表、侧栏、浮岛布局不变，视频独立于音乐静音循环（音乐播放、暂停、切歌、停止均不改变视频时间）。
- 原有模糊度 0–192 px（默认 56）应在真实视频帧上连续生效；遮罩 0–100% 与页面文字对比度按原设置工作。0 px 应保留原始视频清晰画面。视频在背景与浮岛真实玻璃同屏时观察边缘折射和文字前景是否清晰。
- 最小化、托盘隐藏、播放详情/沉浸式、专辑 Mosaic 独立背景进入后，核查全局视频解码和旧图集资源停止；返回时从已显示时间恢复。重新选择同一个文件也应重新打开。关闭并重新打开应用后仍使用本地设置路径；便携设置备份只包含受支持的模式/参数，不含本机视频路径；恢复外观默认不删除视频文件。
- Windows 系统缺少对应编解码器或文件损坏时，界面显示实际错误且不影响音乐；不自动下载编解码器、执行 Wallpaper Engine 项目或联网。Wallpaper Engine 项目选择器仍在单独迁移。用任务管理器及真实 GPU 采样验证资源、帧时间和功耗；交叉构建不能替代 Windows 实机视频/光学验收。

### Wallpaper Engine 本地视频壁纸选择器（Windows）

- 设置 → 外观 → Wallpaper Engine → 选择壁纸：应自动查找 Windows Steam 注册表位置及 `libraryfolders.vdf` 中的本地库，也可「指定目录」选择 Steam 库、壁纸项目目录或其父目录。弹窗结构、搜索、210 px 网格、165 px 行高、预览/按钮、原路径提示与滚动均来自 `WallpaperPickerPopup.qml`。
- 使用自建合成项目（`project.json` 内容如 `{"type":"video","title":"测试壁纸","file":"fixture.mp4","preview":"preview.png"}`，视频/PNG 放同目录）；在同一目录创建另一个 `type:"web"`/`"scene"` 或缺少文件的项目，验证仅完整视频项目显示。搜索标题，点击真实预览后应关闭弹窗并应用静音循环壁纸；刷新、选择其他目录、关闭/取消、Escape 均应正确。不能执行或加载壁纸项目脚本、网页或应用，外部路径/逃逸链接不允许。
- 验证原模糊/遮罩、浮岛玻璃、最小化及独立播放详情资源释放；重启后记住本机选择及额外目录，便携备份不包含项目路径或目录、恢复外观默认只清除选择。Steam 自动发现和 Media Foundation 视频输出由本机验收；云端合成目录及 Windows GNU 链接不是物理 Windows 视觉/功耗证据。

### 酷狗原版目录与洛雪 JS 授权播放

- 发现/搜索中选择原有「酷狗」平台，用公开关键词（例如 Beethoven）测试真实歌曲、专辑、歌单、分页和最多八条输入联想；进入真实专辑/歌单详情、收藏集合并重启恢复。原旧歌单头接口返回不透明模板时，不绕过或伪造标题；已知目录标题保留，单独 ID 打开使用来源/ID，真实歌曲仍由原 special/song 接口返回。推荐列表旧目录服务不可用时保留原错误与切换入口。
- 在 Windows 用自己已授权、合法且兼容 kg 的洛雪测试脚本重新连接，验证 `hash`、`albumAudioId`、`_types`/`types` 中仅使用实际返回的公开质量哈希，并核对优先品质与声明相交的回退、下载规格应只列曲目有真实哈希且脚本声明的规格。实际地址只存在于受授权 SourceHost/媒体传输，不进入歌单/备份/数据库；切换或撤销脚本立即失效。若不声明歌词动作，不自动猜测来源或请求。
- 验证本地曲库与酷狗统一播放队列、预加载、手动/自然切歌、拖动定位、收藏/歌单持久化及应用重启。已有网易云/酷我/B站歌单条目、顺序和历史不应受数据库迁移影响；本地测试使用合成音频或本人有权使用的资源。云端仅验证真实公开目录元数据和合成 SourceHost/数据库，Windows 真实源及 WASAPI 听感另验。

### 咪咕原版目录与洛雪 JS 授权

- 选择原有「咪咕」，搜索公开关键词 Beethoven，核对歌曲/专辑/歌单、分页、联想、打开收藏集合、重启恢复及真实详情。封面仅使用经校验的咪咕公共 `https://d.musicapp.migu.cn/data/oss/...` 图片路径。
- 本机使用本人有权使用的咪咕兼容洛雪脚本，明确授权后复核发送原服务的准确 `songId`/`copyrightId`；声明的播放、下载、歌词动作和实际品质回退分别验收。无对应动作时必须显示未授权或不可用，不能猜测其他 API。
- 检查本地/咪咕/酷狗/网易云/酷我/B站混合队列、手动及自然切换、撤销后禁止继续解析、收藏和歌单持久化；旧酷狗质量字段、已有歌单行及顺序应完好。云端公开目录成功不代表本人真实在线播放和 Windows 输出已经验收。
