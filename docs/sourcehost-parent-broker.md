# SourceHost 父进程与实际 PCM 刷新链路（#16 第三段）

状态：开发集成候选，尚未默认重放，未注册真实在线 provider。唯一实际入口是受信合成脚本测试；不允许接入未经授权的真实音源。固定 Meliora d536f5d405ef69b8b800bfb32e76700fbb10d9e4，固定 SourceHost v1（PR #21）。补丁 0013 在 0010 后重放：blob 30c4f6cd5b102b93e3e69274f9b1f5ade852194e，SHA-256 ea3b5e9dd43226d0d663fc23b28cf4888852851abe53156fbf94471502e22607。Cargo.lock 只新增 Tokio process 已存在的 signal-hook-registry 依赖边，无任何版本改变，原锁 5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2 -> 9e6bb38b6cc8a39dd4ad046134ff779fc39b7a72c65968b3efa5c12623cbff0d。Windows 验证脚本仍须接纳精确新锁指纹，未修改旧测试门。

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
- 该候选补丁尚未加入默认 replay；合并之前独立重放最新主线，并验证 Windows GNU x64 真实链接；不发布或分发。

## LX 逐字歌词到现有 GPUI 界面（补丁 0014）

官方 [洛雪自定义源接口](https://lxmusic.toside.cn/desktop/custom-source) 的 lxlyric 每个字组采用相对行起点的偏移和时长，不是 KRC。对自己的现有 LrcLine/LrcWord 归一化，保留重叠及 0ms 标点、组合字符、普通行，不推断缺失时间；非法或缺失 lxlyric 时使用来源单独返回的普通 lyric。实际本地 LRC 入口也支持合法 LX 字组，未增加第二套歌词渲染器。补丁 blob f314b13b10dcf24ea9f586c528b70e9b5fac55ea，SHA-256 d1e4bbac0fa1cc845265a9a1928f32e4fd390a8f06bc22682ec9eb41bc8ae527。

独立重放 PR #19 的修订队列 + 最新默认补丁后应用 0014，Linux root `cargo test --locked --offline --no-default-features --bin meliora --target x86_64-unknown-linux-gnu ui::lyrics -- --test-threads=1` 19/19 通过（新 3 项含精确 1350/1500/1600ms 时间、重叠、UTF-8、混合普通行、非法时间与独立普通歌词回退）。真实完整 Linux 应用构建通过。Xvfb/llvmpipe 实际载入合成 FLAC 及 LX .lrc，打开 Now Playing，跳至 5s 后恢复播放，到 6s 界面“合成歌词”的“合”字已亮而余字仍灰，未显示原始角括号；普通行没有捏造字时间。未验证 Windows 视觉或实际服务返回的歌词、翻译/罗马音仍待 provider 接入。
