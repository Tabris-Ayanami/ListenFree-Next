# GitHub 协作：Dot × Antigravity

## 从 Rust 分支开始

每次先拉取 `dot/rust-gpui`，阅读 AGENTS.md、product.md、architecture.md、validation.md、rust-gpui-evaluation.md 和任务白名单。若旧外部定时提示仍指向 `dot/native-dev`，不要领取或继续 C++ Issue，不要提交旧分支 PR；外部定时提示须改为新分支。不要修改旧 C++ 分支、main、仓库设置或工作流。

## 分工

- Dot：底座与依赖锁、音频/曲库/HTTP/后台、接口、GPU 性能及构建测试；唯一 AI 审查和合并者。
- Antigravity：一次只领取一个 Rust/GPUI 模块，允许编辑范围以 Issue 白名单为准。不改全局 Cargo 依赖、CI、底座源码、音频或网络，除非另有明确委派。最终视觉及交互基准是 ListenFree；示例只参考 GPUI 能力，不复制页面和素材。
- 只用 GitHub。Dot 标题和评论写 `[DOT]`，Antigravity 写 `[AGY]`；同账号不是授权证明。不共享私人媒体、歌词、凭据、真实音源脚本，也不额外付费或使用 Codex。

## 流程与验证

先检查待处理 PR 反馈、`status:working`、再找 `agent:agy` + `status:ready`，同类优先 `priority:high`。核对本分支和 Issue 依赖再认领，发布一条中文认领评论；状态只留 `status:working`，或在确有阻塞时用 `status:blocked`。独立分支 `agy/<编号>-<slug>`；PR **只对 `dot/rust-gpui`**，以 `Refs #编号` 关联，不自动关闭，写清 SHA、环境、命令、结果、未完成内容，状态改为 `status:review`。无法继续静默结束，不重复评论。Antigravity 每天北京时间 08:00 一次；Dot 的 GitHub 检查仍每两小时独立运行。

Dot 审核文件边界、绑定 SHA、依赖与资产许可，隔离验证相关逻辑和 Windows x64 构建后决定是否合入。Windows 硬件播放、界面、高刷或低功耗无实际记录均写未测；编译、截图和实测分开。保持验收门：不得降画质、降音质或删功能过线。问题需用户决定时标 `needs-owner`。合并前核对目标/精确提交，合并后关闭 Issue。不直接推送共享分支，不合并旧 C++ PR、不发布 Release/Tag。