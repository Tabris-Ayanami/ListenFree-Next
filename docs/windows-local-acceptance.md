# Windows x64 本地播放器 · 独立构建与初次验收

当前目标是完整本地播放器，不等待真实在线源、全量后续页面、液态玻璃深度优化或 165Hz 才交付首版。最终质量与性能目标不降低。本文件用于王璞在自己的 Windows 电脑上独立验收；Dot 不接入用户电脑。

## 构建（MSVC 首选）

1. 在 Windows x64 安装 Git、Rustup、CMake、Visual Studio 2026 或兼容的 MSVC C++ 生成工具（含 x64 工具及 Windows SDK）。已有环境无需重装。在 x64 Developer PowerShell 执行 `rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal` 和 `rustup target add x86_64-pc-windows-msvc --toolchain 1.100.1-x86_64-pc-windows-msvc`。这些是用户自行执行的先决条件，不由 Dot 安装或改权限。
2. 克隆私有仓库的 `dot/rust-gpui`（正式源码迁移合并后；候选期间可以单独 checkout #25 任务分支），不要修改旧 ListenFree 或 main。工作区 `rust/listenfree`，不需要重放 patch。不要复制旧 `.env`。
3. 在仓库根运行 `./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2`（在 x64 Developer PowerShell 中，不改变系统执行策略）。如已缓存依赖可加 `-Offline`；若需要冷缓存先 `cd rust/listenfree; cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc`。低内存可 `-Jobs 1`；快速开发版 `-Profile dev`；需要单元测试加 `-RunTests`。
4. 脚本在成功链接后才生成全新便携目录、`ListenFreeNext.exe` 与精确 `ListenFreeNext.portable` 标记；不自动运行、不自动扫音乐、不上传、不发布。开发构建不得重新分发，依赖和 AAC 等许可核对仍需完成。可自行双击可执行文件。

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
