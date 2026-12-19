# ListenFree Next

**Windows 原生工程**：根目录 CMake 生成 `ListenFreeNext.exe`。参见[构建、打开本地音乐和实机验收](docs/native-milestone.md)。旧实验保留在 `experiments/`，不参与正式构建。

面向 Windows 11 x64 的独立音乐播放器。保留 ListenFree 熟悉的操作和布局，把 Apple Music 在 Mac 和 iPad 上的材质、光影和运动带到这些控件上。后台播放、前台高刷和音质同等重要。

设计与验收规范如下。阶段一原生构建可供试跑，Windows 实机和性能验收仍待完成。

| 入口 | 用途 |
| --- | --- |
| [Dot 执行任务书](DOT.md) | 工作范围、执行顺序、首轮交付和汇报方式 |
| [产品与视觉](docs/product.md) | 逐控件对照、Apple 实景参考、可见行为 |
| [架构候选与兼容契约](docs/architecture.md) | 播放链路、进程边界、音源、渲染实验 |
| [测试与验收](docs/validation.md) | 目标值、工作负载、测量口径与取舍方法 |

## 已确定的边界

- 旧工程只读。以 [ListenFree v0.3.8](https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371) 为可复现参照，发现本地版差异时记录截图和版本。新工程不继承旧工程的技术栈约束。
- 布局、控件顺序和行为按 ListenFree 对齐。材质和运动参照真实 Apple Music。无需概念图。
- 保留洛雪桌面端自定义音源、网易云 API 与哔哩哔哩等在线能力。本地和在线共用播放契约。界面可以完全退出，核心独立续播。
- 设置提供极限性能选项。音质、功能和前台视觉保持一致。用可复现实测选型，未测项目写明待测。

仓库保持私有。只提交新工程及可分享的合成测试数据。不得提交真实音源脚本、密钥、登录信息、用户媒体、数据库、原始跟踪文件或含私人信息的截图。第三方依赖和素材须先核对许可并记录来源。
