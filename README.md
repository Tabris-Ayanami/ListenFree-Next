# ListenFree Next

**Rust + GPUI + Meliora，Windows x64**。本地开发主线 `codex/local-next`；`main` 稳定、`dot/native-dev` 冻结。正式源码维护工作区为 [rust/listenfree](rust/listenfree/README.md)，固定上游 Meliora v0.0.9；不再叠加 UI patch。最终视觉、控件顺序和交互以 ListenFree 为准，Apple Music 仅供材质和动效参考。

## Windows 安装与升级

从[私有发布页](https://github.com/Tabris-Ayanami/ListenFree-Next/releases/latest)下载 `ListenFree-Next-v1.0.0-windows-x64-setup.exe` 及 `SHA256SUMS.txt`，用 `Get-FileHash -Algorithm SHA256` 核对安装包。安装包未签名，仅供本仓库内的个人使用，未取得对外再分发许可。

安装程序仅安装到当前用户。升级前请退出主程序及后台播放核心，再将安装包安装到同一目录。原有便携用户可以选择包含 `ListenFreeNext.portable` 的原程序目录。程序继续使用同目录的 `ListenFreeNextPreview-data`，卸载也保留该目录。不要把安装程序指向个人音乐目录。

在设置中选择「检查软件更新」。Windows 版可使用默认安装位置的 [GitHub CLI](https://cli.github.com/manual/gh_api) 和已有的登录状态读取本仓库最新稳定版，不在应用里保存令牌。未登录时可选择「打开下载页面」，在浏览器用有权访问的账号登录。GitHub 对[未授权的私有资源可能返回 404](https://docs.github.com/en/rest/using-the-rest-api/troubleshooting-the-rest-api)。更新需手动运行完整安装包，保持主程序、独立核心和音源宿主同步。

## 本地播放器构建

Windows x64 Developer PowerShell（MSVC C++、Windows SDK、CMake、Rustup、Git）：

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
rustup target add x86_64-pc-windows-msvc --toolchain 1.100.1-x86_64-pc-windows-msvc
./scripts/build-listenfree-windows.ps1 -Profile release -Jobs 2
```

已缓存依赖时可用 `-Offline`。开发编译可用 `-Profile dev`。加 `-RunTests` 运行测试。构建成功后在全新目录生成主程序、两个辅助程序与便携标记。查看 [Windows 本机验收](docs/windows-local-acceptance.md)、[性能复测](docs/windows-residency.md) 与 [上游来源、许可证及归属](rust/listenfree/UPSTREAM.md)。

为同一提交打包时使用 PowerShell 7、Python 3.11+ 和 Inno Setup 6。输出路径必须尚不存在。打包会核验版本与哈希，收集依赖声明和 FDK 源码，并使用已固定哈希的 Inno Setup 简体中文语言文件。仅上传生成的安装程序与校验文件。

```powershell
./scripts/build-listenfree-windows.ps1 -Stable -RunTests -Profile release -Jobs 8 -OutputDirectory artifacts/v1-bundle
./scripts/package-listenfree-windows.ps1 -Bundle artifacts/v1-bundle -OutputDirectory artifacts/v1-installer
```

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
