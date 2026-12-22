# ListenFree Next

**Rust + GPUI + Meliora，Windows x64**。唯一开发主线 `dot/rust-gpui`；`main` 稳定、`dot/native-dev` 冻结。正式源码维护工作区为 [rust/listenfree](rust/listenfree/README.md)，固定上游 Meliora v0.0.9；不再叠加 UI patch。最终视觉、控件顺序和交互以 ListenFree 为准，Apple Music 仅供材质和动效参考。

## 本地播放器构建

Windows x64 Developer PowerShell（MSVC C++、Windows SDK、CMake、Rustup、Git）：

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
rustup target add x86_64-pc-windows-msvc --toolchain 1.100.1-x86_64-pc-windows-msvc
./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2
```

已缓存依赖时可用 `-Offline`；开发编译可用 `-Profile dev`；`-RunTests` 添加测试。构建成功后在全新目录生成 ListenFreeNext.exe 与便携标记，不自动启动扫描、接入私人资料或分发。查看 [Windows 本机验收](docs/windows-local-acceptance.md) 与 [上游来源、许可证及归属](rust/listenfree/UPSTREAM.md)。实际 MSVC 首次构建、Windows 声卡输出与交互需独立验收。当前不发布安装包。

## 当前重点

1. 完整本地播放器：曲库导入、侧栏、浮岛、详情、歌词、队列、播放控制、持久化与实际音频输出。以前的 Linux 真应用和 Windows GNU x64 链接可作为对应提交的证据，正式源码迁移及改动须增量复验。新导航来自 #24 的独立提交及 Dot 集成修正。
2. 真实洛雪 JS、网易云、B站搜索/点播/歌词与本地在线混合队列（已有受控合成 SourceHost HTTP/PCM 测试，真实服务与 OS 隔离仍待完成）。
3. ListenFree 全部页面、真实液态玻璃、动画、后台分离、165Hz 和测量驱动性能优化。不得降低功能、画质或音质，不因第三阶段阻塞第一阶段。

旧补丁重放 `scripts/prepare-meliora-preview.sh` 只供历史复现，新的产品代码直接修改 Rust 工作区，且保留此前的 PR 与验收证据。此前 C++ 代码仍可查看但不是新播放器入口。

- [产品](docs/product.md) · [架构](docs/architecture.md) · [验收](docs/validation.md) · [协作](docs/collaboration.md)
- [Windows 本地验收](docs/windows-local-acceptance.md) · [上游底座核验](docs/rust-gpui-evaluation.md) · [历史真实播放/交互证据](docs/rust-gpui-smoke.md)
- [SourceHost](rust/sourcehost/README.md) · [合成在线队列与安全边界](docs/sourcehost-parent-broker.md)
- [旧 C++ 归档](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/native-dev)
