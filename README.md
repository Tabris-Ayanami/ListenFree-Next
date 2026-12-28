# ListenFree Next

**Rust + GPUI + Meliora，Windows x64**。本地开发主线 `codex/local-next`；`main` 稳定、`dot/native-dev` 冻结。正式源码维护工作区为 [rust/listenfree](rust/listenfree/README.md)，固定上游 Meliora v0.0.9；不再叠加 UI patch。最终视觉、控件顺序和交互以 ListenFree 为准，Apple Music 仅供材质和动效参考。

## 本地播放器构建

Windows x64 Developer PowerShell（MSVC C++、Windows SDK、CMake、Rustup、Git）：

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
rustup target add x86_64-pc-windows-msvc --toolchain 1.100.1-x86_64-pc-windows-msvc
./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2
```

已缓存依赖时可用 `-Offline`；开发编译可用 `-Profile dev`；`-RunTests` 添加测试。构建成功后在全新目录生成 ListenFreeNext.exe 与便携标记，不自动启动扫描、接入私人资料或分发。查看 [Windows 本机验收](docs/windows-local-acceptance.md) 与 [上游来源、许可证及归属](rust/listenfree/UPSTREAM.md)。实际 MSVC 首次构建、Windows 声卡输出与交互需独立验收。当前不发布安装包。

## 当前重点

1. **并列 P0**：Windows 便携体验版、原 QML 页面、设置和全局视觉统一；正式产品的 GPU 液态玻璃、浮岛与详情连续动效、动态背景和逐字歌词；真实洛雪/网易云/B站、在线播放/搜索/歌单/歌词及本地曲库的完整业务闭环。不要等所有功能完成才交付实际视觉效果。
2. **P1**：独立后台播放、下一首预解析、无缝切歌、快速恢复及极限性能。
3. **P2**：功能与视觉完整后做 Qt 同条件性能对照，再集中实测瓶颈优化。用户已本地编译成功，约 70MB 内存差为初步观察，不是同条件结论。

Antigravity 接手本地开发，先读[交接文档](docs/antigravity-handoff.md)、[长期开发计划](docs/development-plan.md)和[协作规范](docs/collaboration.md)。普通模块直接在开发主线提交，重要架构验证后合并；无额外付费、无权限变更、无正式发行。

旧补丁重放 `scripts/prepare-meliora-preview.sh` 只供历史复现，新的产品代码直接修改 Rust 工作区，且保留此前的 PR 与验收证据。此前 C++ 代码仍可查看但不是新播放器入口。

- [产品](docs/product.md) · [架构](docs/architecture.md) · [验收](docs/validation.md) · [协作](docs/collaboration.md)
- [Windows 本地验收](docs/windows-local-acceptance.md) · [上游底座核验](docs/rust-gpui-evaluation.md) · [历史真实播放/交互证据](docs/rust-gpui-smoke.md)
- [SourceHost](rust/sourcehost/README.md) · [合成在线队列与安全边界](docs/sourcehost-parent-broker.md)
- [旧 C++ 归档](https://github.com/Tabris-Ayanami/ListenFree-Next/tree/dot/native-dev)
