# Windows Preview 1 · 测试入口

Windows 实机打开与出声仍未验证。下面是执行方法和证据边界，**不是 Rust 版 ListenFree 的发布说明**。用干净的 Windows 测试配置，只导入合成 `library` 子目录，不污染原曲库，不用个人歌曲或账号。上游 Meliora 与将来的私有产品预览分开记录。

## 已核验基线

- Meliora v0.0.9 tag 与 Windows x64 Release 构建的源码 SHA 都为 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`；[Windows x64 原生 CI job](https://github.com/li-ming1/meliora/actions/runs/46664245954/job/142701723357) 显示构建和打包成功。
- 云端核验[上游下载](https://github.com/li-ming1/meliora/releases/tag/v0.0.9)：ZIP 13,167,860 字节，SHA-256 `ea518c7a29fa9aa3c8ff5e356d60f50004a0478411963003707c9009fd4a132d`；内部 `meliora.exe` 32,894,464 字节，SHA-256 `2208c2fca9b4a9f6584b99304ebc54ef57c3f96501def7af4d1b628193579ede`，PE Machine AMD64。ZIP CRC 全部通过。大小只是文件占用，**不是运行内存、启动耗时或帧率**。
- 源码确认 CPAL 输出、播放器工作线程、相邻曲目后台预打开、独立曲库 SQLite、HTTP Range (Read/Seek) 及窗口/系统媒体接口。预打开的首次阻塞连接不可即时中止，取消只防止之后的工作被采用或重试；需量化其成本。托盘并不等于退出 UI 进程后继续播放。
- 首次 Windows 实测记录：EXE 哈希、Windows 版本、设备与驱动、显示模式、声卡端点、配置与操作。不能用 Linux、Wine 或上游工作流代替 Windows 真实端点、高刷、功耗。

## 合成夹具与操作

从根目录执行，输出目录必须不存在。Rust 1.100.1 在云端以 `--edition=2024 -D warnings -O` 编译验证。另用 Python wave 校验两段 PCM 与整轨逐字节相等，ffprobe 核实为 stereo 48 kHz PCM，复用目录会拒绝。未在播放器加载它。

```powershell
rustc --edition=2024 -D warnings -O scripts/smoke-fixtures.rs -o "$env:TEMP\lf-smoke-fixtures.exe"
$out = Join-Path $env:TEMP ("lf-smoke-" + [Guid]::NewGuid().ToString("N"))
& "$env:TEMP\lf-smoke-fixtures.exe" $out
```

1. 导入 `library`，确认 Unicode 文件名、滚动选择和两个文件能分别播放；用 `reference.wav` 对照连播波形。保持默认同一输出、无交叉淡入/淡出等处理；用回环检验额外静音、丢样或重样，而非凭听感宣称无缝。确认预加载日志及切歌耗时。
2. 播放、暂停、拖进度再放开、上一首/下一首、调音量、切后台再恢复、切音频设备。确认同名 LRC 正常跳行和拖动后同步；手工逐字与滚动验收仍须专用夹具和截图。基本阶段中仍记录未实现能力，后续按 [产品](product.md) 和 [验证](validation.md) 补齐。
3. 源码自行重编使用原生 Windows MSVC C++ 构建工具/SDK（含 `rc.exe`）、CMake 与 Rust；在固定 Meliora SHA 下先跑 `cargo build --release --locked --target x86_64-pc-windows-msvc`，再对照上游 job 的 feature 组合。标记命令实际结果，而不是假定本流程已经运行。
