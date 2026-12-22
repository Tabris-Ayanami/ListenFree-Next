# ListenFree Next · Rust SourceHost（第一段）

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
- **尚待**：完整 LX API 兼容（crypto AES/RSA/MD5/randomBytes、zlib、压缩脚本、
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
