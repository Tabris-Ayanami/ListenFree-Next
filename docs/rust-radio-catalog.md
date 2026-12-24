# Rust / GPUI 电台目录

依据只读原版 `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371` 的 `RadioPage.qml`、`AppShell.qml`、`radio_service.cpp` 和 `radio_catalog.cpp`，保留三个来源卡片、分类胶囊、广播/播客分段、返回按钮、收藏、刷新、响应式目录和分页。现阶段是可浏览的真实公开目录，不是已授权的在线播放器。

## 正式工程边界

- `meliora-core::online_sources::radio_catalog` 使用原版 Icecast YP XML、Radio Browser 和网易云广播/播客固定 HTTPS 元数据入口。目录请求有大小、超时、页数、身份验证和缓存边界；XML 不允许 DTD、外部实体或未知实体。Icecast 身份仅保存 URL 的 SHA-256，不返回或请求流地址；JSON 只提取明确需要的公开目录字段。
- Radio Browser 保留全部地区/中国/日本/美国/英国及名称过滤。NetEase 分类、广播和播客节目采用各自原始目录语义。网易云受现有可信 CDN 规则限制的封面可以展示，其余不可信地址不请求。
- `RadioHost` 连接真实 GPUI 导航、F1 页面内过滤、300ms 防抖、请求取消与代际检查、来源状态、节目页和收藏。收藏只含经过验证的公开元数据，私有配置 `radio.favorites.v1.json` 原子写入；损坏文件不被覆盖。未新增设置项。
- 播放、插入下一首、外部流和节目音频均未接入。界面明确显示限制，不能假装成功。后续须接入既有授权来源、身份与播放核心链路；不得把目录返回的任意地址直接送给播放核心。跨页面的收藏入口及最终共享玻璃材质仍待接入。
- `quick-xml` 0.41.0 已在现有锁定依赖中使用，本次只将其声明为 `online_sources` 的直接依赖。MIT 许可保存在 `docs/third-party/quick-xml-0.41.0-LICENSE-MIT.md`，对应依赖清单已更新。

## 2026-12-24 云端验证

Linux Rust 1.100.1，正式 GPUI 应用锁定且离线构建；应用测试 412 通过 / 7 忽略、播放核心 181 通过 / 4 忽略，含独立 SourceHost 进程。单独运行真实公开元数据探针得到 Icecast 13245 个规范身份、Radio Browser 首页 30 条、网易云广播 844 条及 13 个含全部的分类、播客首页 29 个和节目第一页 30/31。在线数量随服务实时变化，非固定测试值。

真实 Linux GPUI 交互验证使用独立空曲库便携配置、Xvfb 软件渲染。Icecast 目录、收藏/收藏页、重启后的收藏还原，Radio Browser 美国 + Jazz 搜索及下一页、网易云全部广播（844）和音乐台分类（105）、播客真实封面、打开节目列表（31 条）、800/1000/1400px 响应式布局均实际运行。没有请求任何节目音频，没有上传个人音乐或音源，没有测量 Windows WASAPI/物理 GPU/165Hz/功耗。Windows GNU x64 交叉构建不替代实际 Windows 验收。
