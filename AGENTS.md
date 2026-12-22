# ListenFree Next · Rust / GPUI

> **最终视觉基准是 ListenFree。** 页面、布局、控件顺序、交互和最终视觉验收对照 ListenFree。Apple Music 仅参考材质、光影与动效，不替代 ListenFree 的视觉基准；Meliora、GPUI Apple Music Demo、GPUI Fusion 等只作 GPUI/工程技术参考，不照搬其界面。
>
> **三条常驻分支：** `main` 仅经王璞明确授权才可改动；`dot/rust-gpui` 是唯一开发主线；`dot/native-dev` 是永久冻结的 C++ 存档。每任务一个临时分支，只有通过 [维护核验](docs/collaboration.md#常驻分支与临时分支清理) 才删除。

从 `dot/rust-gpui` 开始。先读 [当前架构](docs/architecture.md)、[Meliora 底座核验](docs/rust-gpui-evaluation.md)、[产品](docs/product.md)、[验收](docs/validation.md)、[协作](docs/collaboration.md) 和本次 Issue。旧 C++ 代码、DOT.md 的旧执行方式及 native-* 文档均为历史记录，不是新分支的技术指令。保留但不修改 `dot/native-dev`；不改 main。

应用主体为 Rust + GPUI。Meliora d536f5d405ef69b8b800bfb32e76700fbb10d9e4 为已确定底座，不再重新大规模选型。第一阶段最高优先为完整 Windows x64 本地播放器：曲库导入、侧栏、浮岛、播放详情、歌词、队列、播放控制、持久化设置及真实音频输出。成熟组件优先复用；不继续扩展自研 C++ 渲染或音频。最终界面严格以 ListenFree 的页面、布局、顺序和交互为准，Apple Music 只提供材质与动效参照；Meliora、GPUI Apple Music Demo、Fusion、NetEase-Music-GPUI、RustMusic 只提供工程技术参照，禁止照搬其 UI 或商业素材。浮岛由左到右：封面/曲名/歌手与专辑，上首/播放暂停/下首，收藏/模式/队列/音量/收起。

Dot 负责底座、播放、曲库、后台、在线源和唯一 AI 集成；Antigravity 仅做 Issue 白名单中的 UI/技术验证。双方通过 GitHub，不共享账号素材、个人音乐、歌词或脚本。旧项目只读。不改可见性、权限、计费或工作流，不买额度，不发布正式版本，不使用 Codex 或接入用户电脑。许可证、第三方素材和依赖逐项核对。未经用户同意不得牺牲功能、画质或音质。

## 2026-12-22 交付优先调整

核对底座、依赖与资产许可后，把已验证补丁整合到直接维护的正式 Rust 工作区；保留准确上游来源、提交历史、修改说明、许可证及第三方声明。已有 patch 仅用于历史可复现和迁移校验，不再新增 UI 页面 patch 或叠加模拟。按 ListenFree 重写页面/布局与组件的 GPUI 源码，保留成熟 Meliora 引擎与共享数据接口，复用已通过的行为实现；不强行照搬 Meliora UI。正式源码工程路径 `rust/listenfree/`（见 README 和 #25）；后续任务白名单指向这里的直接 Rust 源码。不得再建立产品 UI patch。

Dot 可在集成副本或相应 PR 分支直接修复普通编译/API/import/简单布局瑕疵并复测准确修订提交，无需 AGY 重复复制。重大设计变化/复杂功能由原作者修订。优先解决 crates.io 与依赖缓存问题；如果短期不可用，AGY 仅领小型可脱离 GPUI 全构建而自主验证的模块，明确未跑验收项。优先交付本地 Windows，第二优先真实洛雪 JS/网易云/B站统一搜索、点播、歌词和混合队列，第三优先全量页面、液态玻璃、动效、后台分离、高刷和性能；不要让第三阶段研究阻塞第一阶段交付。Windows 本机构建脚本、独立验收步骤和可复现源码必须随工程交付。云端继续独立开发，不等待用户本地测试。复用既有测试证据、锁和缓存，保留必要测试、安全、归属和真实交互验收。


## UI 迁移：以原版 QML 为第一设计基准（2026-12-22）

原版 ListenFree QML 源码是 UI 实现的第一设计基准。旧工程始终只读；可用固定参考 [ListenFree-desktop v0.3.8 / 09e69cfe](https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop)，用户最新明确指定的原版优先。涉及现有页面或组件时，必须直接阅读对应 QML 及依赖组件、AppTheme、AppShell、控制器、Shader 源码，采用 QML → Rust/GPUI 逐组件语义翻译，精确保留：

1. 页面结构、组件层级、控件排列顺序。
2. 所有布局计算公式、尺寸、间距、圆角、响应式规则。
3. 字体、字重、图标、文本截断与对齐方式。
4. 鼠标悬停、点击、拖拽、键盘操作及交互状态。
5. 动画时长、缓动曲线、过渡状态与联动逻辑。

禁止凭印象重新设计已有页面或套用其他播放器布局。允许按 GPUI 渲染机制重建底层组件并升级材质、液态玻璃、光影和动效质感；直接复用已有、确认归属且可合法复用的自有 SVG、图标与其他资源，不引入商业/无授权资产。截图只作最终视觉回归验收，不等待用户提供截图；优先从 QML 代码提取参数、条件与公式，覆盖多窗口尺寸、断点及交互状态做自动化对照。无需通用 QML 翻译器，不引入新的中间 UI 框架，直接由 AI 逐组件翻译成正式 Rust/GPUI 产品源码。已完成页面先核对差异，合格部分保留，仅修正偏差，禁止重复重写。Issue/PR 写清 QML 路径、对应组件/参数、差异及多尺寸/状态验收；没有材料或数据的真实可用性不能用模拟截图代替。