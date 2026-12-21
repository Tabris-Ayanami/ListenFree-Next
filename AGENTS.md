# ListenFree Next · Rust / GPUI

> **最终视觉基准是 ListenFree。** 页面、布局、控件顺序、交互和最终视觉验收对照 ListenFree。Apple Music 仅参考材质、光影与动效，不替代 ListenFree 的视觉基准；Meliora、GPUI Apple Music Demo、GPUI Fusion 等只作 GPUI/工程技术参考，不照搬其界面。
>
> **三条常驻分支：** `main` 仅经王璞明确授权才可改动；`dot/rust-gpui` 是唯一开发主线；`dot/native-dev` 是永久冻结的 C++ 存档。每任务一个临时分支，只有通过 [维护核验](docs/collaboration.md#常驻分支与临时分支清理) 才删除。

从 `dot/rust-gpui` 开始。先读 [当前架构](docs/architecture.md)、[Meliora 底座核验](docs/rust-gpui-evaluation.md)、[产品](docs/product.md)、[验收](docs/validation.md)、[协作](docs/collaboration.md) 和本次 Issue。旧 C++ 代码、DOT.md 的旧执行方式及 native-* 文档均为历史记录，不是新分支的技术指令。保留但不修改 `dot/native-dev`；不改 main。

应用主体为 Rust + GPUI。Meliora 是首选候选，不等于已选定。第一阶段优先可运行的 Windows x64 本地播放、曲库滚动、歌词和可操作浮岛。成熟组件优先复用；不继续扩展自研 C++ 渲染或音频。最终界面严格以 ListenFree 的页面、布局、顺序和交互为准，Apple Music 只提供材质与动效参照；Meliora、GPUI Apple Music Demo、Fusion、NetEase-Music-GPUI、RustMusic 只提供工程技术参照，禁止照搬其 UI 或商业素材。浮岛由左到右：封面/曲名/歌手与专辑，上首/播放暂停/下首，收藏/模式/队列/音量/收起。

Dot 负责底座、播放、曲库、后台、在线源和唯一 AI 集成；Antigravity 仅做 Issue 白名单中的 UI/技术验证。双方通过 GitHub，不共享账号素材、个人音乐、歌词或脚本。旧项目只读。不改可见性、权限、计费或工作流，不买额度，不发布正式版本，不使用 Codex 或接入用户电脑。许可证、第三方素材和依赖逐项核对。未经用户同意不得牺牲功能、画质或音质。