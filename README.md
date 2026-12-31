# ListenFree Next

**Rust + GPUI + Meliora，Windows x64**。本地开发主线 `codex/local-next`；`main` 稳定、`dot/native-dev` 冻结。正式源码维护工作区为 [rust/listenfree](rust/listenfree/README.md)，固定上游 Meliora v0.0.9；不再叠加 UI patch。最终视觉、控件顺序和交互以 ListenFree 为准，Apple Music 仅供材质和动效参考。

## Windows 安装与升级

从 v1.1.0 起，打开设置中的「检查软件更新」。发现新版后点「更新并重启」，播放器会在后台下载完整安装包，核对版本、文件名、大小及 [GitHub 发布资产的 SHA-256](https://docs.github.com/en/rest/releases/assets#get-a-release-asset)。校验成功后保存下载进度、退出播放核心、原目录升级并重启。手动下载入口保留。安装包没有 Authenticode 签名，安装包与预期摘要均来自同一私有仓库，仅供仓库内个人使用。

**首次安装或从 v1.0.0 过渡**。旧版只能发现新版。请完全退出托盘里的播放器及后台核心，从[私有发布页](https://github.com/Tabris-Ayanami/ListenFree-Next/releases/latest)下载一次新版 Windows x64 安装包，可用 `Get-FileHash -Algorithm SHA256` 对照 `SHA256SUMS.txt`。运行安装包并选择现有程序目录。安装到当前用户，沿用同目录的 `ListenFreeNextPreview-data`，卸载也会保留该目录。请勿指向个人音乐目录。

### 私有更新授权

1. 已登录的 [GitHub CLI](https://cli.github.com/manual/gh_api) 可沿用原有会话。没有 CLI 时点击「检查」→「授权」→「创建令牌」。浏览器会前往 GitHub 的[细粒度令牌](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens)页面。使用有权限的仓库所有者账号，选择 `Only select repositories` 下的 `ListenFree-Next`，只授予 `Contents: Read-only`。仅协作者身份可能受 GitHub 对细粒度令牌的限制。
2. 回到「授权」→「输入令牌」，在 Windows 弹窗的密码栏粘贴细粒度令牌。不要输入账号密码。通过 GitHub 验证后保存到当前用户本机 Windows 凭据管理器。令牌过期可重新授权。
3. 可在 Windows 凭据管理器 → Windows 凭据 → 普通凭据删除 `ListenFreeNext:github:Tabris-Ayanami/ListenFree-Next:updates`，再在 GitHub 撤销令牌。令牌不随便携目录、配置导出或安装包流转。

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
