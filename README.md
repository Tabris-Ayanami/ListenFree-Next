# ListenFree Next

当前路线：**Rust + GPUI，Windows x64**。开发分支为 `dot/rust-gpui`。Meliora v0.0.9 已作为隔离预览底座，初版 ListenFree 浮岛、经典播放详情、真实歌词联动与本地歌曲页已合入；实际 Linux 515 首合成曲库导入、播放、虚拟滚动及输入/设置持久化回归、Windows GNU x64 完整交叉链接已验证，Windows 实机及分发许可仍待验证。当前不提供可分发 Windows 安装包。

从本分支根目录运行 `bash scripts/prepare-meliora-preview.sh ../meliora-local-preview`（目标目录必须不存在），默认按 0001–0007 顺序重放隔离、浮岛、播放详情、共享滑杆、便携配置、本地歌曲页和背景回退补丁；`--baseline-only` 仅重放 0001 用于历史对照。详见[源码准备](vendor-patches/meliora/README.md)。

最终 UI 以 **ListenFree** 为基准：保留页面、布局、控件顺序和交互；Apple Music 只参考材质与动效；GPUI 示例与其他播放器只参考工程实现。第一阶段交付本地播放、曲库滚动、歌词和浮岛。当前队列面板与在线链路继续开发；后续仍须满足后台独立播放、洛雪 JS/网易云/B站、低功耗、极限性能模式和 2560×1600 165 Hz 验收；不牺牲画质、音质或功能。

- [产品与视觉](docs/product.md) · [验收标准](docs/validation.md) · [当前架构](docs/architecture.md)
- [候选底座与验证记录](docs/rust-gpui-evaluation.md) · [协作规范](docs/collaboration.md)
- [冻结的 C++ 工程与构建证据](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/native-dev)。本分支保留其历史文件；根 CMake 只能构建旧原型，不是新路线入口。
- [Windows 预览验收与合成播放夹具](docs/rust-gpui-smoke.md)
