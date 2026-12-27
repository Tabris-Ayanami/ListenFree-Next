# ListenFree Next · Rust SourceHost

当前正式播放器已接入独立 SourceHost；仅在 Windows LPAC/Job 隔离成功、用户授权精确脚本 SHA-256 与 HTTPS origin 后才允许真实源调用。本文下方保留各阶段历史验证记录，早期“未接入/停用”描述不代表现行状态。实际 Windows 沙箱验收仍见 `docs/windows-local-acceptance.md`。

回调语义：HTTP 或计时器回调抛异常前已经 settle 的 Promise 继续完成，微任务清空后才决定是否拒绝未完成请求；独立后台计时器/请求链不借用其他歌曲的活动 ID。初始化前未完成的回调异常、执行时限与 VM 资源失败仍为 fatal，取消仍退役整个上下文。`tests/smoke.py` 使用真实子进程验证这些边界。

Issue #20 / #16。实际独立 JS 执行进程，后续宿主由 Meliora 的
`OnlineSourceProvider` 与真实 HTTP 音频链路（PR #18）调用。本目录不是模拟播放器，
也还不是已接入应用的可使用音源。不会读取本地脚本路径、访问账户或直接建立网络连接；
父进程通过管道显式提供用户选择的脚本及授权网络/计时器响应。

## 接口与安全边界

UTF-8 JSON Lines，协议号 1，stdin 命令、stdout 事件；任意帧上限 2 MiB。
父进程必须使用独立子进程并有总操作超时、关闭句柄、杀死/重新创建及最大子进程数限制；
禁止把原始命令/网络结果/脚本或签名 URL 写入日志。当前是接口实现与开发验证，
**尚未实现 Windows Job Object/进程权限隔离、完整父进程网络策略和实际 provider 注册**，
所以不得对未经授权的真实脚本开放，也不得将 QuickJS 本身视为 OS 安全沙箱。
QuickJS 每次进入 JS 的执行限时 500 ms、32 MiB 引擎内存、512 KiB 栈；单次输出最多
128 条、合计 1 MiB。取消活动调用后退役整个 JS 上下文，父进程必须重建；
禁止把可能迟到的 Promise 归因于下一首。等待管道时不消耗 JS CPU，父进程仍须负责超时。
错误只输出固定错误码，脚本异常/console 内容不写日志。子进程不提供 require/process、
文件、OS、fetch 或原生网络接口。HTTP 请求与结果 URL 检查 http(s)、无 userinfo、
无空白控制符；父进程仍需为每次请求、跳转、DNS/地址、端口、证书、代理、
请求头/体大小、响应大小、超时与来源授权做**独立**校验。禁止绕过服务访问限制。

| 父→子 | 子→父 |
| --- | --- |
| 启动 | `hello` 协议及能力列表 |
| `load {script}` | `initialized {data:{sources}}`，或 `http_request` / `timer_set` 等中途事件 |
| `call {id,event:{source,action,info}}` | `result {id,value}` / `error {id,code}`，或异步 broker 请求 |
| `http_response {id,error?,packet:{response,body}}` | 真实 JS 回调及 Promise 队列输出；陈旧 id 无效 |
| `timer_fire {id}` | 触发真实 JS 定时器回调 |
| `cancel {id}` | 取消网络/计时器、`error cancelled`；上下文退役 |
| `shutdown` | 正常退出 |

每个成功命令输出完当前事件后发送 `idle`（等待输入，不保证 Promise 已完成）。
`fatal` 表示进程退出，父进程必须拒绝这次调用并重启。初始化可分多轮异步，
但必须等 `initialized`；一次最多一条活动调用，不得并发复用。取消后不得继续调用。
父进程在收到 HTTP 请求时负责合法请求与取消，响应状态与传输错误分开。
`response.rawBase64` 由子进程转换为 Buffer；`response.body` 与回调第三个参数一致。
命令 ID 由父进程生成，最多 128 个安全 ASCII 字符。

## 已实现与未实现

- **已有**：实际 QuickJS-NG / Rust，LX desktop 2.0 的事件式初始化、request 回调、
  Promise、musicUrl/lyric/pic 结果类型检查、定时器 broker、URL/Buffer 兼容、简短
  scriptInfo 头部解析、更新事件仅标记（不自动打开或更新，不传日志文本）。正式网络
  broker 尚未接入应用；Python 黑盒测试仅作为真实回环 HTTP 的测试父进程。
- **已实现兼容工具**：crypto AES（128/192/256 CBC/ECB，PKCS#7）、MD5、系统随机字节、LX 文档所需的 1024 位公钥无填充 RSA；zlib inflate/deflate 返回 Promise。仅供脚本兼容，不作为应用加密安全方案。不访问文件或网络。
- **尚待**：完整 LX API 兼容（其他 AES 模式、压缩脚本、
  请求选项完整序列化/取消与超时、状态重试以及实际脚本验证）、Windows 权限与资源
  隔离、Meliora 在线队列身份/刷新/缓存与真正的 provider 接入。不能声称已支持所有
  洛雪源或网易云/B站，也不包含任何私人源脚本。

参考：[LX 官方 API](https://lxmusic.toside.cn/desktop/custom-source)；
[官方 Rust 引擎](https://github.com/DelSkayn/rquickjs)；
旧 ListenFree 固定 `09e69cfe03520709aa6b131adbda131516214371`
的 `src/sourcehost/plugin_runtime.cpp` 和 `source_protocol.h`。
沿用事件/Promise 与 parent broker 思路，未复制 Qt 依赖。本项目 C++ 分支仍冻结。
`assets/browser.js` 从该旧提交逐字节复用，SHA-256
`d91de32c8fe113bac0d30aaa3edad1edd7fe2a2e7cd9c0a2cb189396abf74a50`，
来源为 core-js URL/URLSearchParams/atob/btoa 和 buffer 静态兼容资源，
不是私有音源或网络端点；保留 `browser-LICENSES.txt`。
rquickjs 0.15.0 与其中 QuickJS-NG MIT 原文保留于 assets；
依赖 manifests 的许可初核见 [DEPENDENCIES.md](DEPENDENCIES.md)，
未完成全部依赖逐份通知/分发审计，当前不分发。

## 实际验证 · 2026-12-22

Debian 13 x64 / Rust 1.100.1，独立 Cargo.lock，未更新 Meliora 锁。
```bash
cargo fetch --locked --target x86_64-unknown-linux-gnu --target x86_64-pc-windows-gnu
cargo build --locked --offline --target x86_64-unknown-linux-gnu
python3 tests/smoke.py target/x86_64-unknown-linux-gnu/debug/listenfree-sourcehost
cargo build --locked --offline --target x86_64-pc-windows-gnu
```
Windows GNU 使用 MinGW-w64 14 POSIX 工具链与对应 Rust target，设置 linker/CC/AR，
未在 Windows 运行。真实 Linux 子进程黑盒验证通过：20 个（5 源 × 4 音质）真实
回环 HTTP 请求/Promise 返回、额外实际 HTTP 403 区别于传输错误、Buffer raw 与
JSON body、真实 JS 定时器注册/取消/触发、元信息、歌词、拒绝 file://、未知网络响应、
取消退役、死循环/大内存/无限微任务/超长帧与异常脱敏均通过。只使用合成脚本，
回环服务器返回合成 URL，不把本测试说成音频实际播放或在线 CDN 服务已接通。
- Linux ELF SHA-256 `01fea3a64acd83f89686713b11bd17f05f527c6ad274232e5d7316baec1cd133`。
- Windows GNU x64 PE32+ console SHA-256
  `2afe76b4f8d1ab6453564dba85a6d6c1db206f9215b7935ebe35a6d2cdf2f46e`；
  完整交叉链接通过，不代表 Windows 实机执行、IPC、音频性能或发布许可。
- 独立 lock SHA-256 `296e0945da2d4aa4ed42055cfbd4bd554251e5878f94cd727ec655ddebf7cd2b`。

## 桌面端 utility API 兼容（#16）

与 [LX 官方 API](https://lxmusic.toside.cn/desktop/custom-source#globalthislxutils) 和
[上游桌面 preload 固定实现](https://github.com/lyswhut/lx-music-desktop/blob/84b463818107c13933505d937519f3554225f537/src/main/modules/userApi/renderer/preload.js)
核对：字节/字符串、AES CBC/ECB PKCS#7、MD5 十六进制输出、随机 Buffer、
RSA 128 字节左补零的公钥运算、zlib Promise 均对应真实 QuickJS 子进程。未复制上游代码。
不支持未验证的 AES 模式、非 1024 位公钥或超限数据；未支持一般 Node crypto。
单次输入/输出上限 512 KiB，子进程累计 8 MiB、最多 128 次，
每次入口前后检查既有 500ms deadline；无 private key/decrypt 接口。
拒绝无效及截断 zlib 流和超限解压，错误不输出脚本、数据、密钥或异常细节。
tests/utils_smoke.py 使用独立 Node crypto/zlib 生成合成向量和临时公钥，
对子进程真实 IPC 进行交叉验证；保留 tests/smoke.py 原 HTTP/Promise 回归。
新增锁定依赖仅 SourceHost 独立锁，未更改 Meliora Cargo.lock；分发许可仍待完整审核。
该工具补齐不改变生产入口的禁用状态，不代表真实第三方脚本已获授权或在线服务可用。

2026-12-23 Debian 13 / Rust 1.100.1：实际 Linux QuickJS 子进程测试均通过：
六种 AES 模式与 Node 对照、UTF-8/二进制 MD5、两种 PEM 公钥格式的 RSA 输出、
随机字节、双向 zlib（Node/Python 对照）、错误、截断、超限与调用预算；原
20 个源/质量组合回环 HTTP、取消、调度和资源边界回归通过。新增依赖许可表
来自完整 locked Cargo metadata，未移除或更新旧锁内的版本。
Windows GNU x64 SourceHost 完整链接 PE32+ AMD64，未执行 Windows，未测试 OS 沙箱。

## Windows SourceHost 隔离启动与本机验证

Windows 11 使用正式 Rust launcher：`--sandboxed`，由受信任父进程用管道启动；
基于 [Microsoft AppContainer 启动指南](https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer)
和 [进程属性 API](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)。
每次随机创建独立 profile，采用零 capability 的 LPAC（ALL APPLICATION PACKAGES opt-out），
仅继承 stdin/stdout/NUL stderr，传给 CreateProcessW 的环境块只有常量 `LOCALAPPDATA=.`。Job List 在 CreateProcessW 原子附加
进程数 1、进程内存 160 MiB、关闭即杀进程。进程 suspended 时核验实际 AppContainer/LPAC
标记、零 capabilities、SID 与专用 Job，成功才 resume；worker 再核验 LPAC/job 后才输出
hello isolation=windows-lpac-job。15 秒 wrapper watchdog；超时/失败均拒绝，不退回普通进程。
在 Windows 的受控 fixture 父进程也检查 hello 标记后才发送合成脚本。
无参数路径仍只供既有受信合成测试。Linux 对 --sandboxed 明确返回失败。
不主动调整文件 ACL、用户防火墙、管理员设置或添加网络豁免。
如包所在目录不可执行或机器策略不支持 LPAC，则正常启动失败而非放宽权限。
正常退出尝试 DeleteAppContainerProfile；测试强制终止时由测试父进程清理自己生成并传入的随机 nonce profile。
生产父进程崩溃恢复仍需要受控清理流程，不能删除未知 profile。

在 Windows 11 开发机上，使用独立合成测试，不需私人音源或在线账号：
```powershell
cargo build --locked --target x86_64-pc-windows-msvc
python tests/windows_sandbox_smoke.py target/x86_64-pc-windows-msvc/debug/listenfree-sourcehost.exe
```
通过条件包括：不在沙箱内直接进入 worker 被拒绝；父进程能读取合成文件/连接回环监听，
LPAC native probe 不能；Job 禁止子进程、wrapper 被杀后 worker 输出管道迅速 EOF；
真实 QuickJS 20 组合、父代理 HTTP、Promise、定时器、限制与取消保持通过。
本地 Windows 11 build 26300 上，空环境会使 CreateProcessW 返回 203。SDK 列出的
`TokenIsLessPrivilegedAppContainer` 查询返回 87。保留 LPAC 创建策略，父进程在
恢复线程前和 worker 在握手前都用 [AccessCheck](https://learn.microsoft.com/windows/win32/api/securitybaseapi/nf-securitybaseapi-accesscheck)
核验实际令牌。两份内存描述符分别要求 All Application Packages 拒绝和
All Restricted Application Packages 允许。任一权限结果不符、API 失败或其他令牌查询
错误都会拒绝启动。类 46 可用时还要求其返回 1。运行 `cargo test --locked --release --target x86_64-pc-windows-msvc`
可验证挂起的普通 AppContainer 会被拒绝，测试不会恢复其线程。

本机探针中，父进程和包装进程可初始化 Winsock，LPAC 内 WSAStartup 返回
10107，监听器未收到连接。此结果只证明 worker 未能初始化网络，尚未执行 connect。
在能初始化 Winsock 的系统上，探针必须实际得到 WSAEACCES，超时或其他错误均失败。
文件与子进程探针都要求权限拒绝。
以上不是可启用第三方脚本的安全认证；每个 SHA-256 的明确网络 origin 同意、
撤回、生产专用入口和处理异常 profile 的回收仍是必要门槛。真实脚本继续停用。
