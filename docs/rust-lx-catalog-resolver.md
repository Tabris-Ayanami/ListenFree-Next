# 正式目录身份 → 授权 SourceHost 解析（#16，队列接线前置）

只读原版 ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371：
`src/qmlbridge/source_controller.cpp:823–884` 的 resolve 规则，
`src/online/platform_catalog.cpp:150–163,544–567` 的 trackId、songmid/rid 与 sourceMusicInfo 映射，
以及 SettingsPage.qml 的原版在线播放音质三档（FLAC / 320k / 128k，默认 FLAC）。

- 实际 SourceHost IPC 在启动前验证请求结构、平台、动作和非空 musicInfo；在同一子进程成功初始化后再次核对该实例声明的平台与动作，未声明不得发出 call。musicUrl 保留原版选择规则：所选音质可用则使用它，否则优先 320k，仍不支持则使用首个已识别的声明音质；保持原声明顺序并去重，无可用音质拒绝。pic/lyric 选择其原 action type。没有新增设置项，当前播放音质设置在真实队列接通前仍保持原位待接入，不做假开关。
- `AuthorizedLxTrack` 以显式选择的 `SourceSelection` 独立激活代次、结构化 kw/wy 歌曲 ID 与原音质偏好组成可持久化的稳定身份；只接受已实现目录歌曲，不接受专辑/歌单 ID、URL、文件路径或未支持的平台。真实目录字段按原 sourceMusicInfo 生成 songmid/rid/source/trackId/name/singer/albumName/duration 等，未知 per-track types 不伪造。
- `resolve` 使用现有 `Session::run_approved` 固定 Windows 受隔离子进程及显式 HTTPS 来源授权，不允许 Linux 执行任意用户脚本；返回私有 `ResolvedLxMedia`（不实现 Debug/serde），消费时同时获取临时媒体路径与受限 MediaAccess，不能把 URL 当成目录身份或授予隐含权限。返回前校验 broker 与精确激活代次一致；同一脚本重新选择也不能使用先前 token。无共享缓存许可，另一源站拒绝。
- 后续真实统一队列应把上述稳定身份和不含 URL 的 opaque marker 保存在会话；音频线程/预取线程只在内存解析并附带该受限 access，切歌/预加载/Seek/刷新及撤销都需核对当前代次。当前未绑定播放器或启用目录菜单播放，不宣称可在线点播。仅使用不请求媒体的合成脚本和合成目录记录测试；Windows MSVC、LPAC/Job 实机及实际合法线上点播未测。
