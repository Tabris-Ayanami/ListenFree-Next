# ListenFree Next

当前路线：**Rust + GPUI，Windows x64**。开发分支为 `dot/rust-gpui`。Meliora 进入底座验证，尚未作最终选型。本分支当前不提供新的 Rust Windows 可运行版本。

最终 UI 以 **ListenFree** 为基准：保留页面、布局、控件顺序和交互；Apple Music 只参考材质与动效；GPUI 示例与其他播放器只参考工程实现。第一阶段交付本地播放、曲库滚动、歌词和浮岛。后续仍须满足后台独立播放、洛雪 JS/网易云/B站、低功耗、极限性能模式和 2560×1600 165 Hz 验收；不牺牲画质、音质或功能。

- [产品与视觉](docs/product.md) · [验收标准](docs/validation.md) · [当前架构](docs/architecture.md)
- [候选底座与验证记录](docs/rust-gpui-evaluation.md) · [协作规范](docs/collaboration.md)
- [冻结的 C++ 工程与构建证据](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/native-dev)。本分支保留其历史文件；根 CMake 只能构建旧原型，不是新路线入口。
- [Windows 预览验收与合成播放夹具](docs/rust-gpui-smoke.md)
