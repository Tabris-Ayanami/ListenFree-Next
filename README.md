# ListenFree Next

当前路线：**Rust + GPUI + Meliora，Windows x64**（已确定，不再进行大规模选型）。开发分支为 `dot/rust-gpui`。Meliora v0.0.9 已作为隔离预览底座，初版 ListenFree 浮岛、经典播放详情、真实歌词联动、本地歌曲页与真实播放队列面板已合入；实际 Linux 515 首合成曲库导入、播放、虚拟滚动及输入/设置持久化回归、Windows GNU x64 完整交叉链接已验证，Windows 实机及分发许可仍待验证。公共 HTTP 传输与本地队列接续回归已通过（实际 Linux 回环播放、100/100 media 测试、HTTP 模式 Windows x64 完整交叉链接），真实音源与 Windows 驱动仍未验收。当前不提供可分发 Windows 安装包。2026-12-22 已转向正式源码迁移，下一步优先 Windows 本地完整播放、中文导航、ListenFree 页面直接维护及本机构建脚本，保留上游许可和归属。历史补丁仅供迁移复现，不再创建新的 UI patch。

从本分支根目录运行 `bash scripts/prepare-meliora-preview.sh ../meliora-local-preview`（目标目录必须不存在），默认按 0001–0008、0010–0014、0016 顺序重放隔离、浮岛、播放详情、共享滑杆、便携配置、本地歌曲页、背景回退、队列面板、公共 HTTP、清空队列和测试入口补丁；`--baseline-only` 仅重放 0001 用于历史对照。详见[源码准备](vendor-patches/meliora/README.md)。

最终 UI 以 **ListenFree** 为基准：保留页面、布局、控件顺序和交互；Apple Music 只参考材质与动效；GPUI 示例与其他播放器只参考工程实现。第一阶段交付本地播放、曲库滚动、歌词和浮岛。当前真实在线 provider 与队列浮层 AppShell 集成继续开发；后续仍须满足后台独立播放、洛雪 JS/网易云/B站、低功耗、极限性能模式和 2560×1600 165 Hz 验收；不牺牲画质、音质或功能。

- [产品与视觉](docs/product.md) · [验收标准](docs/validation.md) · [当前架构](docs/architecture.md)
- [候选底座与验证记录](docs/rust-gpui-evaluation.md) · [协作规范](docs/collaboration.md)
- [冻结的 C++ 工程与构建证据](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/native-dev)。本分支保留其历史文件；根 CMake 只能构建旧原型，不是新路线入口。
- [Windows 预览验收与合成播放夹具](docs/rust-gpui-smoke.md)
- [在线 HTTP 传输与回归验收](docs/online-http-preview.md)
- [真实 Rust / QuickJS SourceHost](rust/sourcehost/README.md)：独立进程执行、回环 broker 及 Windows x64 交叉链接已验证，受信开发合成 provider 已实际接入；真实源及 OS 权限隔离仍待完成。
- [真实播放队列面板](docs/listenfree-queue-panel-preview.md)：根测试 158 通过，实际 Linux 515 曲库与 Windows GNU x64 链接通过，Windows 实机待验收。
