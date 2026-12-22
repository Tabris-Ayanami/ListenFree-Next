# ListenFree Rust / GPUI：共享 HTTP 播放链路

范围：Issue #16 的第一段（公共播放传输与回归），不是完整在线音源产品。
基于 Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`、
GPUI CE `ae7c41157feb180ce096cd1afdb2d6b48850b539`，未改 Cargo.lock。
目前开发验证使用出厂默认本地模式或显式 `online_sources` 模式；继续禁止上游
`online` 更新器与 `kugou` 账号功能。没有 API 账号、公开服务请求或个人媒体。

## 实际改动

- 保留原生产 `HttpRangeSource`、预取、Symphonia 解码、PCM 管线和播放队列。
  增加真实回环 HTTP 206/403 测试，比较本地与网络解码 PCM，不引入模拟播放器。
- 修复无具体 provider 的 `RefreshContext` 生命周期编译问题。
- 修复命令行 URL、无路径 URL / userinfo / query / fragment 的日志脱敏；
  HTTP 队列项复用 provider 元数据，未解析的直接 URL 不再当作磁盘文件探测。
  直接 URL 的队列行可能暂时缺标题；实际播放模型可获得内嵌元数据，后续 provider
  接入时统一补齐。不要把未知标题当作已实现的在线列表元数据。
- USB/音频输出设备行为没有重写，不宣称系统硬件无缝播放已验收。

## 验证记录（2026-12-22）

测试源码：0001–0007 按主线顺序应用，随后 0010；
0010 SHA-256 `8262f471bb81f75d45854a6bb525c4941190828ab9552e9cc6b32eaf3285d2af`。
干净上游重放、正反向 apply 和 diff --check 通过。24 个实际修改/新增源文件
与交叉构建输入 SHA-256 一致。rustfmt 检查唯一差异是 0001 已存档的 Win32
互斥量格式（并非 0010 变更）。环境为 Debian 13 x64 / Rust 1.100.1，
隔离 Cargo 缓存；所有媒体均由合成夹具生成。

```bash
cargo test --locked --offline -p meliora-core --no-default-features \
  --features online_sources --lib media:: -- --nocapture
cargo build --locked --offline --no-default-features --features online_sources \
  --bin meliora --target x86_64-unknown-linux-gnu -j4
```

- media 单元与真实传输回归 100/100 通过（2.02 s 为该测试集执行时长，不是
  播放时延）。实际 PCM 测试使用 120 秒、48 kHz、16-bit 单声道合成 WAV，
  起点、95 秒跳转、4 秒回跳分别比较 1024 个解码 f64 样本位模式。
  观察到 >6 MiB Range 请求、403、一次 URL 刷新和回跳读取。
- Linux GPUI 完整 app 链接通过，ELF SHA-256
  `3fbaa1597e52a2f1ff17758ff69949f58f5d7ea1f519ebf069383f7caadad008`。
- Linux 软件渲染 Xvfb / llvmpipe + 虚拟 PulseAudio 输出，实际启动应用且同一队列
  第一个条目为回环 HTTP 12 秒合成 FLAC，第二个是合成 24 秒本地 FLAC。
  两次运行均观测到网络流、PCM 提交、下一首预开、EOF 自动选中 index 1 并
  附加预开本地流；日志不含合成 query 哨兵，正常退出。在首次运行曾出现
  虚拟音频 ring 写超时/设备重建；复测亦有 ALSA I/O error 和 ring 超时。
  这证明真实链路和队列接续，不证明无卡顿、输出间隙或 Windows 音质。
- `scripts/smoke-http-preview-linux.sh` 的参数为已经链接的 Linux HTTP app、
  `scripts/smoke-now-playing.py` 生成的 library 目录及一个不存在的结果目录。
  需要 Xvfb、xauth、xdotool、PulseAudio、OpenSSL、Python3；软件 Vulkan/font/ALSA
  环境可由现有 Debian 13 引导脚本和环境配置准备。脚本仅启动合成回环服务，
  不扫描普通曲库。可配置 LF_HTTP_DISPLAY、LF_HTTP_PORT、LF_HTTP_PULSE_PORT
  及 LF_X_TCP。退出码 0 的复测验证上述有序日志证据；不做时延阈值判断。

## 后续门槛

Windows GNU x64 完整交叉链接已通过（MinGW 14 POSIX / Rust 1.100.1，
dev profile；热缓存，2m21s，不是全新构建耗时）：
```bash
bash scripts/build-meliora-preview-gnu.sh PREPARED_SOURCE NEW_OUTPUT dev http
```
产物 249,804,224 bytes，PE32+ x86-64，SHA-256
`9f625834487525326a669b15747561ce92bbace9e5539e35b29826b4575d721d`。
可移植标记存在，未发现额外 MinGW 运行时 DLL 导入；FDK 临时兼容改动
恢复原 SHA-256 `e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6`。
没有执行 PE，没有做系统依赖可用性、硬件输出或发布验证。
Linux 默认无网络特性的完整 app 重编译也已通过（45.91s 热缓存，ELF SHA-256
`c353e9688a137fcb4ac86f1c21b7a2533e2673538faac6464ea2e825de3cc832`）。
向默认本地 app 提供同一对 HTTP+本地文件时，负对照观测到回环服务器无请求、
本地文件打开；要求 HTTP 成功的 smoke 按预期退出非零。不是完整本地 UI 回归。
源码继续 compile_error 禁止 upstream online/kugou feature。
不发布 PE；Windows 实机启动、音频驱动输出、真实在线提供方、JS 脚本兼容、
网易云/B站、最终 UI、165Hz/低功耗实测与发布许可证门槛仍未完成。
