# 产品与视觉验收

**原版 ListenFree QML 源码是 UI 实现的第一设计基准。** 逐组件语义翻译原版 QML、AppTheme、AppShell、相关控制器及 Shader 至直接维护的 Rust/GPUI 源码；先按代码参数、条件和计算公式做多尺寸自动化对照，截图仅用于最终视觉回归。保持原页面结构、所有控件顺序、布局、字体与交互行为，合格部分不重写。Apple Music 仅供材质与动效升级参考，不能替换原版布局。详见 AGENTS.md。

## 布局以 ListenFree 为准

先核对旧版的 [AppShell.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/AppShell.qml)、[FloatingPlayer.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/FloatingPlayer.qml) 和 [NowPlayingPage.qml](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/pages/NowPlayingPage.qml)。以相同客户区、缩放比例和操作录屏补充静态截图。逐页登记入口、动作、反馈、禁用态、快捷键、焦点顺序、窄窗行为与返回位置。

| 区域 | 必须保留的关系 | 验证动作 |
| --- | --- | --- |
| 主框架 | 左侧圆角侧栏及发现、歌单、电台、歌曲、专辑、艺术家、我的收藏各入口。顶部搜索和窗口控制、内容区及队列入口保持原位置与层级 | 经搜索进入专辑再返回，检查筛选、焦点、选中项与滚动位置 |
| 底部浮岛 | 跨侧栏和内容区。左侧为封面、曲名、歌手与专辑。中间为上一首、播放或暂停、下一首。右侧为收藏、播放模式、队列、音量、收起。保留进度条与两侧时间 | 拖进度、切歌、长按播放模式切换无尽、展开队列、收起后暂停和恢复。直播状态对照原波形及可用动作 |
| 音量 | 悬停向上展开竖向胶囊。滚轮调节、点击静音、拖动中移出热区仍保持展开 | 快速进出后开始拖动，跨边界再释放，确认数值、静音状态与焦点一致 |
| 播放详情 | 点击封面从浮岛连续展开。经典用方形封面，满溢铺满左侧且底边悬停显示控件。保留沉浸歌词、动态封面、MV 和背景选择 | 切歌、拖动歌词、开关 MV，展开到一半反向收回。封面、文字、圆角及阴影都从当前帧继续 |

完整展开先按旧版 720 ms 对照。容器、封面、信息和控件各自编排，短行程按剩余距离与当前速度收敛。快速反向、缩放和跨屏时应连续，无闪帧、双封面或点击穿透。

## Apple Music 决定材质和运动

开工时检查最新版的 [Mac 音乐](https://support.apple.com/zh-cn/guide/music/welcome/mac)、[Mac 歌词](https://support.apple.com/zh-cn/guide/music/musf438ffc97/mac)、[iPad 音乐](https://support.apple.com/zh-cn/guide/ipad/ipad3cf219ca/27/ipados/27) 和 [iPad 播放器](https://support.apple.com/zh-cn/guide/ipad/ipad9a4ba1e8/27/ipados/27)，记录系统版本和参考日期。运动和光学效果同时参考 [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) 和 [Materials](https://developer.apple.com/design/human-interface-guidelines/materials)。只链接参考，不打包 Apple 的截图、图标、字体或其他资产。

1. 侧栏、浮岛、弹出控件负责导航与交互。玻璃下的封面和文字随滚动实时改变折射、散射、边缘高光和染色。连续圆角与接触阴影要能说明控件的厚度和悬浮距离。列表正文保持干净，避免每行叠一层玻璃。
2. 前景文字和图标保持原分辨率。按背景亮度调整局部对比度，深浅色、纯白封面、全黑封面和彩色条纹均应清晰。玻璃重叠处检查发白、脏边、重影和背景错位。无障碍模式支持减少动态和增强对比度。
3. 默认尝试系统背景材质与封面色融合。应用内折射只取自身可见内容。桌面透感交给系统合成器，不采集桌面。保留纯色、模糊封面和动态流转等背景偏好。
4. 在 100%、125%、150% 缩放及窄窗、最大化下，用同一组自制封面和中英混排长标题对照。提交含静止、慢滚、快速滚动、按压、反向动画和逐字歌词的可复查结果。画质偏差逐项记录，由用户决定是否接受可见取舍。

## 2026-12-25 首批产品视觉验证

真实 GPU 液态玻璃为并列 P0，不等待全部页面。实际列表滚动经过浮岛、浮岛展开/收起及快速反向、音量控件悬停拖拽、点击封面进出播放详情、动态背景下逐字歌词弹性滚动；检查真实采样、模糊、折射、边缘高光、色融合、清晰前景和停绘。保留原 QML 布局/操作基准，材质和质感向最新版 macOS/iPadOS Apple Music 与 Liquid Glass 升级。不以静态渐变或普通半透明冒充；见 [长期开发计划](development-plan.md)。
