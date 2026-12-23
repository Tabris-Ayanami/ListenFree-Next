# SourceHost 父进程与实际 PCM 刷新链路（#16 第三段）

状态：#22 开发集成候选；候选分支已加入默认重放，未注册真实在线 provider。唯一实际入口是受信合成脚本测试；不允许接入未经授权的真实音源。固定 Meliora d536f5d405ef69b8b800bfb32e76700fbb10d9e4，固定 SourceHost v1（PR #21）。补丁 0013 在 0010 后重放：blob 30c4f6cd5b102b93e3e69274f9b1f5ade852194e，SHA-256 ea3b5e9dd43226d0d663fc23b28cf4888852851abe53156fbf94471502e22607。Cargo.lock 只新增 Tokio process 已存在的 signal-hook-registry 依赖边，无任何版本改变，原锁 5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2 -> 9e6bb38b6cc8a39dd4ad046134ff779fc39b7a72c65968b3efa5c12623cbff0d。候选 Windows 验证脚本按实际功能存在与否校验精确新锁或旧锁指纹。

## 实现

- 实际 Rust 父进程使用 Tokio 子进程与 JSON Lines，stdout 帧 2MiB/512 事件，12 秒总截止，最多 2 个活动子进程、每进程 16 个 HTTP/计时器作业；子进程环境清空，stderr 不记录，掉线/异常/取消丢弃上下文。独立校验 action/结果 URL，HTTP 失败与响应状态独立；父进程拥有请求/计时器取消和进程生命周期。
- 具体测试 transport 仅接受同一个显式 127.0.0.1 合成服务器 origin，关闭代理与跳转，只支持 GET 和规定非凭据头，读取上限 512KiB；不支持外部服务。未来实际 transport 必须用授权 origin、DNS/地址校验、跳转、证书、端口/头/体/并发/超时策略，媒体与封面 URL 路径同样验证；Windows 受限子进程/Job Object 安全门未完成，QuickJS 不是 OS 沙箱。
- 增加真实独立 JS 子进程 -> resolver JSON HTTP 路由 -> 实际 Meliora HTTP Range/Prefetch/Symphonia 解码；同一合成 track identity 经过一次 >6MiB 位置 seek 的 HTTP 403 后重新执行 JS resolver，获取新 URL；初始及两个定位点与同一份本地 WAV PCM 逐样本比较。不用个人媒体、真实音源或外部 CDN。原 provider-free 回归保留。

## 已执行（2026-12-22，Debian 13 / Rust 1.100.1 / GNU x64）

独立子进程重新从精确 PR #21 源、锁构建。基于 Meliora 固定源 + 0010 core 部分 + 本补丁：
```sh
export LISTENFREE_TEST_SOURCEHOST=/absolute/path/to/built/listenfree-sourcehost
cargo test --locked --offline -p meliora-core --features online_sources --target x86_64-unknown-linux-gnu lx_sourcehost_live_http_range_and_refresh_preserve_decoded_pcm -- --ignored --nocapture
# 同一实际链接的 core 测试程序再以 --test-threads=1 运行
```
- 实际 core 148 passed / 0 failed / 1 ignored（额外明确运行的真实子进程 PCM 刷新测试 1/1 passed，0.44 秒，不是性能基准）。包含独立的真实子进程请求、跳转拒绝、跨 origin 拒绝和既有 HTTP Range/PCM。
- 当前只是实际 core 解码链路，**不是整个 UI 队列稳定身份、下一首本地接续、WASAPI、Windows 实机或网易云/B站/洛雪完整兼容已通过**。后续正式 provider、权限安全门、实际 app 队列和实机、许可证分发门必须继续完成。
- 本段早期测试是 core 层；下文记录最新候选与完整应用测试。不得发布或分发。

## LX 逐字歌词到现有 GPUI 界面（补丁 0014）

官方 [洛雪自定义源接口](https://lxmusic.toside.cn/desktop/custom-source) 的 lxlyric 每个字组采用相对行起点的偏移和时长，不是 KRC。对自己的现有 LrcLine/LrcWord 归一化，保留重叠及 0ms 标点、组合字符、普通行，不推断缺失时间；非法或缺失 lxlyric 时使用来源单独返回的普通 lyric。实际本地 LRC 入口也支持合法 LX 字组，未增加第二套歌词渲染器。补丁 blob f314b13b10dcf24ea9f586c528b70e9b5fac55ea，SHA-256 d1e4bbac0fa1cc845265a9a1928f32e4fd390a8f06bc22682ec9eb41bc8ae527。

独立重放 PR #19 的修订队列 + 最新默认补丁后应用 0014，Linux root `cargo test --locked --offline --no-default-features --bin meliora --target x86_64-unknown-linux-gnu ui::lyrics -- --test-threads=1` 19/19 通过（新 3 项含精确 1350/1500/1600ms 时间、重叠、UTF-8、混合普通行、非法时间与独立普通歌词回退）。真实完整 Linux 应用构建通过。Xvfb/llvmpipe 实际载入合成 FLAC 及 LX .lrc，打开 Now Playing，跳至 5s 后恢复播放，到 6s 界面“合成歌词”的“合”字已亮而余字仍灰，未显示原始角括号；普通行没有捏造字时间。未验证 Windows 视觉或实际服务返回的歌词、翻译/罗马音仍待 provider 接入。

## 实际队列与 HTTPS 策略（补丁 0016，2026-12-22）

- 固定开发专用 `listenfree_source_smoke` feature（release 编译拒绝），显式受信合成 SourceHost 入口注册真实 OnlineSourceProvider，现有 OnlineIdentity/队列/刷新/HTTP 解码/预打开下一首路径，缓存键包含质量；正常本地构建不包含该参数，也不注册真实脚本。保留来源稳定 title/artist/album，避免容器内临时 tags 覆盖队列显示，音频元数据和 ReplayGain 不变。
- ApprovedHttpsBroker 仅允许显式授权 HTTPS origin、公开可路由 DNS 地址并固定解析结果，不启用代理/跳转，限制请求方法、头、JSON/raw/form、体积、时限；拒绝凭据头、IP/内部地址、不支持的 multipart。已执行 4 项策略单测，不代表真实公网服务/媒体策略通过。实际第三方源仍须完成 Windows 受限子进程/Job Object、用户授权、媒体与图片请求政策、实际网络协议、服务适配；不开放用户脚本。
- 精确补丁 0016 blob `0bd06b50351710c337f29d4e7766bec5eb60987f`，SHA-256 `e7805ca2ad23e5054552861cf0982a746ab5dd4279092eb57ab88e3703f290f9`。基于最新主线 0cf61f07614b101e2a73aef14ccd86bfd4c07a7f，候选默认重放 0001–0008、0010–0014、0016（0015 为独立待审导航 PR）；新目录（含空格）默认和 baseline 重放成功，与实际测试源 38 个变化路径逐字节一致。锁仅 Tokio 既有依赖边，不改变版本或解码能力。
- Debian 13 x64、Rust 1.100.1：完整 Linux `cargo build --locked --offline --no-default-features --features listenfree_source_smoke --bin meliora --target x86_64-unknown-linux-gnu` 通过；正常无 feature 本地版本完整链接通过。Root 161 passed/7 ignored；playback 156 passed/2 ignored；core 157 passed/1 ignored，另明确运行实际 resolver/PCM 忽略测试 1/1 passed（0.42s，非性能基准）。
- 实跑 `scripts/smoke-lx-source-queue-linux.sh DEV_SOURCE_SMOKE_APP PINNED_SOURCEHOST SYNTHETIC_FIXTURE_LIBRARY NEW_RESULTS_DIR`，Xvfb/llvmpipe、合成 FLAC、paced ALSA file/null FIFO（虚拟端点）：resolver expired -> HTTP 403 -> resolver fresh -> 真实 Range / FLAC 解码 -> 48k stereo float32 PCM -> 下一首预打开本地合成 FLAC，实际推进队列 index 1。重复捕获 5,132,288 字节，1,222,095 非零 float32 样本，SHA-256 0673583071df2cfee0bc21249be29f30a658f40ab7e0ffe8b930ed8b6cc00356；队列稳定 identity 与来源 title 持久化，截图验证弹岛与队列 title 一致，真实 PCM 流而非音频模拟器。上游刷新后的 path 仍可能未写入 session（保存的是旧候选 URL，live 路径已更新）；尚不宣称完整重启恢复。此测试非实际声卡、无 Windows 运行、无 GPU/power/165Hz 数据，也非真实网易云/B站/洛雪音源。
- 修订脚本 blob 160b9b512e9b027446907c2884d81b7d2d4e3fb3：等待图形表初始化及音频提交、拒绝空截图、捕获子进程完整退出；上述重复实测与该脚本一致。GPUI 固定浅 fetch 缓存种子脚本实际新缓存、重复跳过及 offline cargo metadata 通过，后续云冷启动时可复用。
- 同一 38 路径精确候选源 Windows GNU x64 dev / source-smoke 完整交叉链接（非 cargo check）成功，PE32+ AMD64，251,166,751 bytes，SHA-256 4825a9e67154ca6acdf1e1e32e0edc1ad0a4b5e32c49cdb802d5d6920bb023d2；FDK AAC 临时兼容头恢复原 SHA-256 e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6，不禁用 AAC。Windows 仅开发链接证据，未启动、未实际 WASAPI、未验证 MSVC 或分发权，不发布。

## 正式 Rust 源码：实际媒体授权路径（#16）

源代码已迁入 `rust/listenfree`，不再重放新补丁。LX 队列身份在播放线程转换成显式媒体授权，初次打开、下一首后台预打开、失败取新链及流中 Range 重连携带同一份授权；预打开快路径必须同时匹配路径与授权。真实第三方脚本尚无用户授权和 OS 隔离入口，因此此类身份默认拒绝，不能回退到普通 URL 或本地文件。开发专用受信合成脚本只允许已安装的环回 origin 的两条固定媒体路径。

为将来通过授权界面批准的 HTTPS 媒体 origin，使用 `ApprovedHttpsBroker` 的实际连接策略：严格主机白名单与 443 端口，完整 DNS 答案均须公开单播，固定该次解析结果，无系统代理、无重定向，TLS 证书验证不降级；每次 GET/Range 都重新校验。仅解析、连接、响应头和单次块读取有期限，不以 JS JSON 请求的 4 秒总期限截断整首音频。刷新结果在更新队列路径前也验证，日志不打印完整签名 URL。受限媒体不读取、不布防 legacy 公用整曲缓存（包括预打开挂载后），不允许进入普通本地文件读取器。

此阶段只建立实际音频流安全入口和可测试的固定 fixture，不等于第三方音源可启用。正式源配置必须绑定脚本摘要、用户明确 origin 授权及撤销机制；Windows 受限进程隔离、独立图片/歌词/下载安全入口、真实在线搜索和平台协议仍待完成。未完成前不向这些无授权路径传入第三方源数据，也不降级至全局 HTTP client。既有明确 legacy provider（以及先前的 provider-free 合成测试）路径行为保留。

2026-12-23 验证：Debian 13 x64、Rust 1.100.1，正式 Linux 应用启用开发 fixture 的完整链接与正常无 feature 的本地程序链接均通过。实际合成源的过期 URL 403 → SourceHost 刷新 → Range FLAC 解码 → 下一首本地 FLAC 预打开并挂载；全局缓存开关为 true，受限源没有生成共享音频缓存文件；虚拟 ALSA 端点采集 5,312,512 字节、1,251,518 个有限非零 48 kHz 双声道 float32 样本。这是功能证据，不是性能基准或物理声卡测量。Core 160 passed / 1 ignored，Playback 157 passed / 2 ignored，另明确执行真实子进程/Range seek/PCM 对比用例通过；包含混合 DNS 答案拒绝、实际 HTTP 302 禁止跟随、刷新越界地址禁止连接、未授权身份禁止本地回退及预打开报告禁止跨授权覆写。正常 Linux 便携首启 0 曲，导入 3 首，普通配置/日志 sentinel 不变，无效便携标记拒绝启动。最终与 #44 原版 Classic UI 修订联合的 Windows GNU x64 dev 完整交叉链接成功，PE32+ AMD64 SHA-256 `7b05a99e9fcd39456cff49ab17770fcadb3b8b0ba28a8e7bd60c6ff922815a22`；FDK AAC 临时兼容头恢复原 SHA，未移除解码功能。没有 Windows 实机、WASAPI、真实服务测试，也未公开任何版本。

## 本地音源导入管理（#16，待启用）

设置中的独立「音源」入口对用户明确选择的 UTF-8 JS 文件做有界读取（1 MiB），只读取首个元数据注释、计算 SHA-256，显示名称/版本/字节数/摘要；确认导入后把刚刚审核的精确字节保存到当前 ListenFree 独立本地数据目录的 `pending-lx-sources/<sha256>.js`。不重新读取选中的源文件、不覆盖已有内容、相同摘要去重。列表只显示仍与内容摘要一致的普通文件，移除需要再次确认，仅移除应用副本。UI 将所有已导入项明确标记为 inactive，当前音源为空。无脚本 eval、无 HTTP、无自动更新或上传，元数据不是授权。下一阶段由受限 Windows 子进程、用户按摘要及明确 HTTPS origin 授权并实现撤销之后，才允许把真实脚本交给 SourceHost；现有仅受信合成开发测试的 runtime 边界保持不变。
