# 原版发现页与授权在线计划歌词

对应 #16。固定原版 ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371：`DiscoverPage.qml`、`SongRow.qml`、`SettingsPage.qml`、`LyricsPanel.qml` 既有界面；`src/qmlbridge/source_controller.cpp:830–909` 的 action/type/metadata 契约；`src/online/platform_catalog.cpp:226–228`、`src/online/lyric_sources.cpp:117–118,258`、`src/online/lyric_matching.h:13–46` 的网易云歌词接口、YRC→LX 时间映射及辅助歌词选择。没有新增或删减设置项、浮岛控件或改动歌词布局。LX 原始接口参照其 [官方说明](https://lxmusic.toside.cn/desktop/custom-source)。

- 发现页每日推荐、榜单预览歌曲的双击、播放/下一首、对应右键播放/下一首/添加队列操作通过同一已授权的正式播放队列；严格按发现数据代次、平台、精确推荐/榜单上下文、行号和歌曲身份查找。不把榜单、收藏、下载或未授权来源伪装为可播放。不复制其他页面布局。
- 只有用户主动选中、授予来源且完成已有的重新连接后才显示已验证声明的播放动作。切换、撤销或重连时同步重置发现快照与在线歌词。点击时仍复核来源；播放时仍须 OS 沙箱和 HTTPS 授权门。
- 正式歌词实体使用稳定队列身份，按当前歌曲、授权代次、可见性及加载代次检查；不向保留的队列标记发起 HTTP、不扫描为本地文件、不保存签名 URL。普通 LRC、真实 LX 逐字、翻译和罗马音进入同一现有解析/共享显示路径。准确匹配时间戳，不伪造缺失的时间/辅助文本。迟到结果不能覆盖另一首，也不能跨源授权生效。
- 普通洛雪网络源通常只声明 musicUrl；仅对确实声明 lyric 的来源调用其已隔离的 lyric action。对于已明确选定、已连接的网易云曲目，无 lyric 声明时使用原版固定 HTTPS 歌词接口，但仍要求该源当前授权中包含 `https://music.163.com`。使用现有严格 HTTPS broker（公共解析地址、DNS 固定、禁止重定向/凭据/任意 URL）；不自动添加授权，不绕过失效/拒绝。采用原版 yrc/ytlrc/yromalrc 优先规则，非法/缺失逐字轨回退普通 lrc/tlyric/romalrc。
- 暂未接入酷我原生歌词接口、B站音频/歌词及账户凭据后端；其他平台只有已声明并获准的歌词动作可用。真实 Windows 服务端响应、授权弹窗、切歌连续播放和音频设备验收必须由本机执行。

开发验证见本 PR 的实际命令/结果。所有测试资料均为合成无意义数据；不读取或下载真实歌曲、个人音源或账号凭据。
