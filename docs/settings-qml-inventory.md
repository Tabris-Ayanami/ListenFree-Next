# 原版设置页功能清单（强制验收基准）

原版只读参考：ListenFree-desktop @ 09e69cfe03520709aa6b131adbda131516214371，music_player_desktop/pages/SettingsPage.qml。以下按实际 QML 顺序从 SettingsGroup 提取标题、稳定键和控件类型；原 QML 的 detail、默认值、options、enabled/visible、控制器调用与确认流程仍为唯一依据。行号用于定位，不能用本清单替代读取源码。

**用户明确要求（2026-12-23 22:30 北京）**：设置功能项、分类、分组、顺序、值域、默认值、条件显隐、动作和持久化必须按原版 QML/依赖/控制器实现，不能因 Meliora 已有功能而擅自增加，也不能因后端未接好而删掉原项。原版未支持的底座附加设置暂保留代码，不作为正式设置项展示；需要变更产品范围时先取得用户明确同意。未实现原项仍保留明确、不可误操作的原位置/状态，不得假成功或保存无实际作用的值。真实安全授权属于原音源管理流程的安全边界，不是随意新增普通功能。禁止把原版 Qt 版本/旧应用版本冒充新程序真实版本。

## 基本／语言与启动（L562）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 语言 | ui.language | select | 576 |
| 字体 | ui.fontFamily | select | 577 |
| 登录时启动 | app.launchAtLogin | toggle | 578 |
| 启动时全屏 | window.startInFullScreen | toggle | 579 |

## 基本／自定义显示设置（QML L583–715）

- 应用动画 ui.motionEnabled、动效节奏 ui.motionStyle（Elegant / Bright，依赖动画开启状态）、界面刷新率上限 ui.refreshRateLimit（原版 60 / 90 / 120 Hz 三个按钮与实际限制行为；2026-12-26 用户明确授权新增「无上限」第四档，默认仍 60；不另外擅增固定 144/165 等档位）。

## 资料库／资料库概览（L717）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 歌曲 | 只读信息 | info | 731 |
| 音乐目录 | 只读信息 | info | 732 |
| 索引状态 | 只读信息 | info | 734 |

## 资料库／音乐目录（L737）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 添加音乐目录 | library.addFolder | action | 751 |
| 自动监听音乐目录 | "library.autoWatch" | toggle | 752 |
| 音乐目录（每个已添加目录） | library.removeFolder + ":" + path | action | 754 |
| 重新扫描资料库 | library.rescan | action | 760 |
| 合并重复歌曲 | library.analyzeDuplicates | action | 761 |

## 播放／启动与队列（L767）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 启动后自动播放 | playback.autoPlayOnLaunch | toggle | 781 |
| 恢复播放位置 | playback.restorePosition | toggle | 782 |
| 默认播放模式 | playback.defaultMode | select | 783 |
| 歌曲播放行为 | playback.playActionBehavior | select | 784 |
| 随机播放后清理历史 | playback.clearShuffleHistory | toggle | 785 |

## 播放／音频输出（L790）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 输出设备 | audio.outputDeviceId | select | 804 |
| 设备断开时暂停 | audio.pauseOnDeviceRemoval | toggle | 805 |
| 播放时防止系统休眠 | playback.preventSystemSleep | toggle | 806 |
| 任务栏显示播放进度 | window.showTaskbarProgress | toggle | 807 |

## 播放／音质与播放错误（L811）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 智能过渡 | "playback.transition.smart" | toggle | 825 |
| 在线播放音质 | "playback.quality" | select | 826 |
| 播放错误时自动跳过 | playback.skipOnError | toggle | 827 |

## 外观／播放详情与应用背景（L832）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 播放器样式 | "nowPlaying.playerStyle" | select | 846 |
| 动态封面 | "appearance.dynamicArtworkEnabled" | toggle | 847 |
| 专辑页样式 | "appearance.albumLayout" | select | 848 |
| 播放详情背景样式 | nowPlaying.backgroundStyle | select | 849 |
| 背景类型 | "background.type" | select | 850 |
| 背景图片 | "background.chooseImage" | action | 851 |
| 背景颜色 | "background.chooseColor" | action | 852 |
| 背景视频 | "background.chooseVideo" | action | 853 |
| Wallpaper 壁纸 | "background.chooseWallpaper" | action | 854 |
| 背景模糊度 | background.autoBlurPx（AutoCover）或 background.blur（其他） | slider | 855 |
| 遮罩透明度 | "background.mask" | slider | 856 |

## 外观／歌词（L861）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 歌词字号 | lyrics.textSize | slider | 875 |
| 歌词对齐 | lyrics.alignment | select | 876 |
| 当前歌词位置 | lyrics.currentLineAnchor | select | 877 |
| 强调当前歌词 | lyrics.currentLineScaleEnabled | toggle | 878 |
| 模糊非当前歌词 | lyrics.inactiveBlurEnabled | toggle | 879 |
| 弹性滚动 | lyrics.springScrollingEnabled | toggle | 880 |
| 显示翻译 | lyrics.showTranslation | check | 881 |
| 显示罗马音 | lyrics.showRomanization | check | 882 |
| 辅助歌词顺序 | lyrics.secondaryLineOrder | select | 883 |
| 中文转换 | lyrics.chineseConversion | select | 884 |
| 逐字歌词 | lyrics.wordTimingEnabled | toggle | 885 |
| 卡拉 OK 高亮 | lyrics.karaokeEnabled | toggle | 886 |

## 下载／文件保存（L891）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 启用下载 | download.enabled | toggle | 905 |
| 下载目录 | download.folder | action | 906 |
| 文件命名 | download.fileNameTemplate | select | 907 |
| 同时下载数 | download.maxConcurrent | select | 908 |
| 同名文件处理 | download.existingFilePolicy | select | 909 |

## 下载／歌词文件（L914）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 保存独立歌词文件 | download.lyrics.externalFile | toggle | 928 |
| 歌词编码 | download.lyrics.encoding | select | 929 |
| 原文 | download.lyrics.content / Original | check | 930 |
| 翻译 | download.lyrics.content / Translation | check | 931 |
| 罗马音 | download.lyrics.content / Romanization | check | 932 |
| 逐字信息 | download.lyrics.content / WordTiming | check | 933 |

## 下载／嵌入音频文件（L937）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 封面 | download.embedContent / Artwork | check | 951 |
| 歌词 | download.embedContent / Lyrics | check | 952 |
| 艺术家 | download.embedContent / Artist | check | 953 |
| 专辑 | download.embedContent / Album | check | 954 |
| 尝试其他音源 | download.tryAlternateSource | toggle | 955 |

## 音源／自定义音源选择与管理（QML L958–1033）

- 当前音源及「音源管理」入口；同时间仅一个音源，管理对话框的导入、切换、更新及删除要读实际被引用组件与 sourceController。不得把所有操作堆成另一种设置页。已有显式 SHA/源站授权在管理流程中保留并诚实标明安全状态。

## 音源／来源显示（L1034）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 来源名称 | source.nameStyle | select | 1048 |

## 账号／网易云音乐（L1052）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 当前账号： | account.netease.inputCookie | action | 1066 |

## 账号／哔哩哔哩（L1073）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 当前账号： | account.bilibili.inputCookie | action | 1087 |
| 将哔哩哔哩纳入音源 | account.bilibili.sourceEnabled | toggle | 1091 |

## 快捷键／应用内快捷键（L1099）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 启用应用内快捷键 | "shortcuts.application.enabled" | toggle | 1113 |
| 播放/暂停 | shortcuts.application.playPause | shortcut | 1114 |
| 上一首 | shortcuts.application.previous | shortcut | 1115 |
| 下一首 | shortcuts.application.next | shortcut | 1116 |
| 聚焦搜索 | shortcuts.application.focusSearch | shortcut | 1117 |
| 返回 | "shortcuts.application.back" | shortcut | 1118 |
| 恢复默认快捷键 | shortcuts.resetDefaults | action | 1119 |

## 快捷键／全局快捷键（L1124）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 启用全局快捷键 | shortcuts.global.enabled | toggle | 1138 |
| 播放/暂停 | shortcuts.global.playPause | shortcut | 1139 |
| 上一首 | shortcuts.global.previous | shortcut | 1140 |
| 下一首 | shortcuts.global.next | shortcut | 1141 |
| 提高音量 | shortcuts.global.volumeUp | shortcut | 1142 |
| 降低音量 | shortcuts.global.volumeDown | shortcut | 1143 |
| 恢复默认快捷键 | shortcuts.global.resetDefaults | action | 1144 |

## 备份与恢复／导出与导入（L1150）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 导出设置 | settingsBackup.export | action | 1164 |
| 包含本机路径 | settingsBackup.includeDevicePaths | toggle | 1165 |
| 导入设置 | settingsBackup.import | action | 1166 |
| 本机路径处理 | settingsBackup.devicePathHandling | select | 1167 |
| 恢复默认设置 | settings.resetDefaults | action | 1168 |

## 其他／外观模式与窗口（L1174）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 外观模式 | appearance.mode | select | 1188 |
| 窗口透明效果 | window.transparencyEnabled | toggle | 1189 |
| 关闭按钮行为 | window.closeAction | select | 1190 |
| 关闭时询问 | window.askBeforeClosing | toggle | 1191 |
| 系统托盘 | tray.enabled | toggle | 1192 |
| 托盘图标样式 | tray.iconStyle | select | 1193 |

## 其他／搜索与列表（L1197）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 启动时聚焦搜索 | search.focusOnLaunch | toggle | 1211 |
| 记住列表位置 | list.rememberScrollPosition | toggle | 1212 |

## 其他／缓存与索引（L1216）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| 封面与界面资源缓存 | cache.resources.clear | action | 1230 |
| 清空资料库索引 | library.clearIndex | action | 1231 |
| 清空歌单收藏 | playlist.clearSavedLists | action | 1232 |

## 关于／应用信息（L1238）

| 原版控件 | 稳定键或动作 | 类型 | QML 行 |
|---|---|---|---|
| ListenFree | 只读信息 | info | 1252 |
| 复制诊断信息 | diagnostics.copy | action | 1253 |
| 检查软件更新 | updates.checkManually | action | 1254 |
| 打开下载页面 | updates.openReleasePage | action | 1255 |
| 开源许可 | about.licenses | action | 1256 |

## 当前偏差与实施顺序

PR #63 的设置壳仅完成分类栏和底座旧控件接入，不能算原版完整设置迁移：目前有底座独有的默认启动视图、网格尺寸、滚动条等控件与附加分类（均衡器、听歌统计、可选酷狗）；这些未经用户批准不能作为原版设置项。先逐项映射真实可复用的现有后端（资料库、设备、播放恢复、外观/歌词、托盘与滚动位置），控制器尚未接通的原项留在正确分组并诚实标识，不引入无效存储。再完成在线来源、下载、账号、快捷键、备份、诊断等真实后端。保留底座内部能力而不擅自扩大入口；对原版对应的非设置页面功能按其原页面继续保留。每个 PR 必须列本清单对应项及真实交互、保存/重启、条件显隐、危险动作确认等证据。

此清单所有源定义均来自固定原始 QML；未完成行不算验收通过。

## 正式 Rust/GPUI 迁移进度（#66，第一步）

`src/ui/settings/original_rows.rs` 按源 QML 声明 11 个分类、23 组和 106 项（含动态目录行、四个自定义显示/音源控件以及条件显示项），不再把 Meliora 的附加配置分类混入正式设置页。原项的选项、初始显示值及说明源于 QML；仍缺真实控制器的项目留在原位置并标为「待接入」，不伪造设置成功，也不写无实际作用的占位值。

本步已连接实际后端：中英文切换与持久化、应用动画开关、启动全屏和自动播放、资料库歌曲数/目录/索引状态与添加/移除目录及扫描、监听目录、播放时防休眠、记忆列表位置、跟随系统/浅色/深色、Windows 关闭行为、真实版本及诊断入口。音源管理分离为对话框，已存在的本地脚本审查/停用安全流程保留；线上导入、真实音源执行及授权尚未完成。未测试的平台行为以 Windows 本机验收为准。

后续按原 QML 逐项接入（包括显示卡/动效、恢复播放位置、输出设备/播放模式/音质、背景/歌词、下载、账户、快捷键、设置备份、安全清理等），进一步对照原始控件视觉与交互，不增删产品设置。#66 保持开放直至完整实现，不以本步的行数或禁用占位视为功能完成。

### 歌词首批真实显示设置

直接依据 `SettingsPage.qml` L875–886、`NowPlayingPage.qml` L488–502 和 `LyricsPanel.qml`，补齐「显示翻译」「显示罗马音」「辅助歌词顺序」「逐字歌词」「卡拉 OK 高亮」的持久化及实际呈现。罗马音与主歌词分离，默认不显示；没有辅助歌词的行不生成空白内容，只有翻译和罗马音同时开启时才可更改顺序。真实字级数据关闭时回退整行文字；卡拉 OK 关闭时不扫色。禁止为未含字级数据的歌词伪造逐字时间。按原 QML 的 checked:true/false（包含动态默认属性）修正其他待接控件的默认显示，仍保持明确禁用。

### 快捷键（#71、#72）

依据原版 `SettingsPage.qml` L1099–1148、`SettingsRow.qml` L181–231、`shortcut_service.cpp` 和 `AppShell.qml` 的 `navigateBack`、`focusSearch`，正式接入原有两个分组、两个启用状态、十项绑定与两组独立重置（不新增快捷键设置项）。应用内默认开启：Ctrl+F5、Ctrl+Left、Ctrl+Right、F1、Esc；全局默认关闭：Ctrl+Alt+F5、Ctrl+Alt+Left、Ctrl+Alt+Right、Ctrl+Alt+Up、Ctrl+Alt+Down。候选校验、同作用域冲突、录入吞键、Escape 取消、清空、分类切换、失焦、确认重置以及持久化均走实际程序；应用内暂停/播放、前后切歌和返回使用真实应用动作，而不是模拟。当前 F1 调用已存在的真实曲库搜索界面，原版 AppShell 行内搜索联动仍由 #36 完成。已有搜索提示跟随真实绑定，禁用/清空时不再显示失效按键。Windows 全局热键接线复用 message-only 托盘窗口，`RegisterHotKey` 使用 MOD_NOREPEAT，注册失败不写入失败候选，先注册新组合再释放旧组合，保留旧配置并显示错误；全局音量每步 5%，与原版一致。Linux（含云端验收）没有 Windows 注册接口，原全局五项、开关和重置仍显示但明确禁用。Windows 交叉构建仅证明代码链接，键盘布局/OEM/小键盘/媒体键、系统注册冲突、后台触发和注销等实机验收尚待进行。没有新的产品设置；#66 其余设置保持原位置与真实状态。

### 原版三个滑块（#73、#74）

逐项依据 `SettingsPage.qml:855–856,875`、`SettingsRow.qml:232–261`、`ProgressBar.qml` 与 `LyricsPanel.qml:441,454,662`。使用同一原版轨道与 handle、11 px 数值间距、按下/拖动实时变化、松手不再次改值、滚轮归一化 ±0.04、120 ms 曲线与系统减弱动效。歌词字号实际读写 16–48 px（默认 28 px），主歌词和逐字同源，辅助文本字号为 max(12, round(主字号 × 0.54))，改变时重新测量虚拟歌词列表；保存使用现有设置存储，不生成额外设置项。原背景模糊和遮罩的原位置、单位、默认值与禁用状态完整保留，目前未接入全局背景渲染器，不能编辑或写无效果字段：AutoCover 默认 round(窗口宽度 × .03)，其他背景 56 px（0–192），遮罩默认 0%（0–100）。全局背景类型和控制器接入后才开启相应设置，Color 模式仍禁用模糊。这里不声称液态玻璃、全局背景效果或 165 Hz 已实现。

云端 Linux x64 / Rust 1.100.1 的正式程序实测：3 首合成 FLAC、带字级时间及翻译的合成 KRC。在 1000×660 实际播放详情中，28/48/16 px 字号及翻译随设置变化，点最大、拖至最小、滚轮连续两次由 16→18，恢复到 16 后正常退出重启仍为 16；深浅设置窗口 900×660、深色 640×420 滚动到滑块均实际呈现。虚拟音频端点捕获 84,650 个非零 s16le 样本（非物理声卡）。背景两项保持明确禁用；Windows 实机和最终样式、硬件性能未测。

### 原版恢复播放位置（#66）

原版 `SettingsPage.qml` 的 `playback.restorePosition` 默认 true；`src/qmlbridge/portable_session.cpp:restoreQueue/saveQueue/shutdown` 始终恢复队列与当前项，只有进度受此设置约束，启动自动播放独立。正式播放线程新增原子恢复命令：打开成功后校验时长、恢复位置；不自动播放时暂停后定位，命令完成前不进入音频生产循环。独立启动文件参数沿用既有优先级。正常退出与现有 300 秒 app_data 崩溃兜底保存当前本地曲目路径、队列槽位、位置和时长；队列文件或身份不匹配、过期/越界、时长差超过 1 秒时拒绝恢复旧位置。未承诺崩溃前最后一秒、真实在线源恢复或 Windows 实机。

Linux 实际 GPUI：第二首 55 秒合成 FLAC，拖动后暂停 21.629 秒正常退出，重启同一曲目仍暂停在 21 秒；关闭原版开关后重启同一曲目从 0 秒暂停。再次启用恢复并开启启动自动播放，暂停位置 32.496 秒保存，重启后 34 秒处真实播放；日志先定位、后提交首批音频，Pulse 虚拟端点 89,354 个非零 s16le 样本。合成过期槽位（只改隔离测试 app_data 槽位）重启拒绝错误位置，仍在正确曲目的 0 秒暂停。Windows 设备实机待验。

### 原版歌词对齐、锚点和强调（#75 / #77）

依据上述固定 QML 的 L876–880、LyricsPanel.qml L150–210、L335–455、L464–495、L662，正式设置模型保存 `Left/Center/Right`（默认 Center）、`Center/Upper/Lower`（默认 Center，0.50/0.30/0.70）与默认开启的当前行强调；不增加设置。Now Playing Classic 以及共享歌词侧栏使用同一对齐与锚点规则；逐字 Flow 由 GPUI 真实文本测量换行，逐视觉行对齐；翻译独立对齐，主/辅助分别为 600/400 字重。非当前主歌词播放时为 97% 目标，暂停、当前行或关闭强调为 100%，原来的四档离散字号限制保留，避免无限字形缓存，辅助字号不随强调变化。原版浏览恢复 5 秒使用单独可取消任务，暂停浏览也会自动回到当前行，不用循环空转；点击歌词定位取消浏览延迟。修复远距未测量行无法揭示、ListState 绘制 padding 未计入锚点和窗口变宽/变窄时未重新定位的既有问题。

云端实际 GPUI 交互使用两首 90 秒合成 FLAC 与 18 行真实 KRC/翻译：三种对齐、三种锚点、强调开关、播放/暂停、拖进度到 55 秒后打开详情定位第 12 行、滚轮临时浏览及自动返回、900×660 设置页更改、退出再启动仍保存；1000×660 和 800×600 窗口的多行逐字对齐，缩窄和恢复宽度时重新跟随当前行；最终二进制的虚拟 Pulse 输出 89,354 个 s16le 样本全部非零（合成输入，不是 Windows 物理设备）。独立原版语义与共享几何测试均通过。后续正式接入「模糊非当前歌词」和「弹性滚动」（两个原版键默认开启，支持外观备份/恢复）：侧栏和经典详情的虚拟歌词行使用 GPUI GPU 内容滤镜，按照距离、宽度和浏览方式计算失焦半径，进焦 180ms OutCubic、离焦 400ms Linear；播放跟随使用原版歌词间隔相关的解析阻尼弹簧而不是固定缓动，关闭设置或减少动效时直接到锚点。D3D11/WGPU 内容模糊限定采样区域并包含完整核边距。原版首尾各半个实际歌词视口的留白已通过虚拟列表内部非歌曲占位行接入，真实歌词 ID、点击定位及空白间奏行语义不变；每行独立错峰及完整缩放质感尚待补齐。此项新增代码的 Windows 实机视觉、高刷及功耗待测。

### 原版歌曲播放行为（#66）

原版 `SettingsPage.qml:784` 仅有「加入到队列」（AppendToQueue，默认）与「切换到当前列表」（ReplaceCurrentList），`AppShell.qml:447–461` 的播放入口和 `src/qmlbridge/portable_session.cpp:132,849–880` 为语义基准。正式设置只启用该原有行，不增加设置。模式随设置保存，双击、单曲播放按钮和歌曲菜单的播放动作共用实际单条播放线程命令。Append 模式只追加不存在的歌曲；如果已经在实际队列中则定位它，已经播放的当前曲目保持位置，暂停的当前曲目继续播放。Replace 模式按当下列表上下文去重、保持展示顺序并定位实际选中曲目；上下文失效时不误播第一个条目。仍保留显式播放全部、插入下一首、加入队列等独立命令。原版 SongContextMenu.qml 只有一条立即播放动作，移除与此冲突的额外 Meliora「从这里播放」重复入口。

本地身份采用路径的词法规范化而不是标题/数据库 ID，Windows 路径依原版不区分大小写，Linux 则保留其区分大小写的文件语义；非 Unicode 路径不经有损转换。在线身份使用独立音源脚本／平台／曲目，不依赖临时 URL，直接 HTTP URL 保持精确字节以避免合并不同签名权限；真实第三方音源仍未启用。追加模式不为一次点击构造整个列表，队列搜索只短时持共享锁取 Arc 快照，实际操作顺序由播放线程负责，不用可能已过期的 UI 队列长度或两次打开流。

云端 Linux GPUI 实际回归：三首合成 FLAC，空队列第一首双击只加入该首，第二首加入后为两首；定位约 55 秒暂停，再双击同曲在原位置继续、队列仍为两首，随后双击已有第一首也未增加数量。原版下拉切换到 Replace 后歌曲右键播放并选择正确曲目，正常退出重启后仍保留该模式；清空队列后双击第二首，三首按曲库当前排序进入队列，真实当前槽位为第二首。Append 和 Replace 的 Pulse 虚拟输出各捕获 89,354 个 s16le 样本且全非零。真实播放线程测试记录选择、重复、暂停续播、洗牌下替换和失效上下文；原有队列回归通过。Windows GNU 完整交叉链接通过，不是 Windows 实机、最终材质或高刷测试。

### 原版随机播放历史（#66）

直接依据固定 SettingsPage.qml:785、src/app/platform_settings.cpp:228、patches/qmmp/0006-shuffle-history-cycle.patch，接通原「随机播放后清理历史」开关，默认 true。关闭时保留本轮随机顺序，向前、向后回绕均不重排，队列撤销记录和可预测的下一首预开保持有效。开启时在边界重新洗牌，按原版补丁语义把当前槽位视为新一轮已听的首项，前进至另一可播槽位（仅一首可播则回退该首）；不改现有普通单曲循环、列表循环和插队行为。修改该设置保持当前播放流、进度和队列位置，若预开的回绕目标因新值失效则丢弃并清除失败冷却。原版开关之外没有新增设置；完整五种播放模式和长按无尽模式仍是独立待接入项。

云端实际 GPUI（1000×660 播放器、900×660 设置）导入四首 12 秒合成 FLAC：默认开，实际关闭后完整两轮自然播放顺序为 1→4→3→2→1→4→3→2→1，两次回绕均真实挂接预开的第 1 首；从第一槽手动上一首到第 4 槽，再下一首回第一槽，顺序不变。正常退出重启后仍关闭且保留队列。在最后槽暂停切回开启，当前槽未改变；手动下一首从 2→4，新轮顺序为 2、4、1、3，随后自然播放 4→1→3→2，边界未立即重播 3。虚拟 Pulse 输出关闭和开启两种模式分别捕获 89,354 和 84,650 个非零 s16le 样本（合成诊断输入，不是物理声卡）；重新开启亦实际落盘。独立原版设置、队列边界和真实播放线程预开失效验证通过。Windows MSVC、WASAPI 与性能待本机验收。

### playback.defaultMode implementation contract
Fixed source: SettingsPage.qml:783; AppTheme.qml playbackModes; FloatingPlayer.qml and NowPlayingPage.qml mode button; RoundIconButton.qml 700 ms hold; PortableSession::cyclePlaybackMode, setPlaybackMode, appendEndlessTrack. Original choices are LoopAll (fresh default), Shuffle, LoopOne, Endless, StopAfterCurrent; click cycles LoopAll→LoopOne→Shuffle→StopAfterCurrent→LoopAll (Endless→LoopAll), long press toggles Endless↔LoopAll. Default and actual runtime mode share one setting; earlier Meliora queue flags are migrated only when this setting was absent. Online-source identities remain unchanged. Endless uses the real local SQLite catalog, random starting row, missing-file checks outside the playback thread, different path preferred, singleton fallback, one generation-tagged request per boundary. An item enters the actual queue only at advancement, not while precaching. No extra settings.

### 原版播放错误自动跳过（#66）

固定原版 SettingsPage.qml:827–828、PortableSession::fail 及 onPositionChanged（原设置 `playback.skipOnError` 默认开启、600ms 后尝试下一首、连续五首失败停止、有效播放位置超过五秒重置计数）。正式播放线程实际执行同一规则；失败不修改队列、播放模式或设置，不把无效本地文件静默跨过以绕开失败上限。手动播放/切歌、暂停、队列变更和关闭开关取消旧的自动切换请求。单曲循环遇到实际解码失败时自动前进而不是永远重试同一项；只有一首或“播完当前停止”时结束；设备输出故障与未获授权的音源不被当成可跳过的普通曲目错误。异常期间才有短暂取消检查，正常暂停/停止仍保持阻塞等待。终止时真实 toast 显示失败或五次失败汇总，具体媒体错误保留在运行日志，不在界面透露签名 URL。

Linux Debian 13 / Rust 1.100.1 的正式 GPUI 程序通过实际命令行队列导入六项损坏或缺失的诊断 WAV 和一项正常诊断 WAV：默认开启时依次尝试前五项，显示“连续五首播放失败，已停止播放”，无第六次自动尝试；从原设置页关闭后再试第五项仅失败一次，保持同一位置，不再自动切换；正常退出重启后开关仍关闭。重新开启、手动重试后，实际从第五项到第六项，再到第七项正常音频，虚拟 Pulse 端点采集 351694 个 s16le 样本，其中 230214 个非零，截图窗口 1000×660 / 设置 900×600。播放错误使用真实解码器而不是模拟错误开关；测试用文件仅为合成诊断信号，无私人歌曲。独立播放线程覆盖五次实际打开故障、关闭与重新开启、600ms Deadline 前不前进、暂停及关闭开关取消、恢复正常非零 PCM 后重置计数。Windows 原生设备和 MSVC 实机仍需独立验收。

增量回归：错误触发的无尽候选请求具有独立等待标记，关闭跳过或用户取消时撤销实际代次；有效空候选返回只汇总一次，迟到回调不重新启动。输出设备致命故障由引擎显式类型与解码错误区分，不能用退避时钟猜测错误来源；模拟持久设备故障的真实播放线程用例确认停在原槽且无自动跳过。新增两组独立实际线程测试通过，完整播放域回归通过。


### 原版专辑页样式（#85）
固定 SettingsPage.qml:848：仅保留 Flow（轮转，原版默认）、Grid（网格）、Mosaic（拼窗），顺序不变，不增加独立 List 或其他布局设置。Grid/Mosaic/Flow 均连接真实专辑页面和持久化。Flow 通过 GPUI GPU 投影整张专辑卡片并翻转封面倒影，独立保存原版 albumIndex；Windows 原生视觉仍需实机验收。实际局部筛选遵循 AlbumMosaicPage.qml 的 title + artist；不会另外产生一个设置项。

### 原版基本设置「显示设置」两张卡片（#88 / #90）
固定 SettingsPage.qml:584–715：应用动画开关与 Elegant/ Bright（优雅/明快）同卡片，原有刷新率上限独立 60、90、120 Hz 三档，60 默认；没有新建设置或增加 144/165 档。正式设置页已按 QML 卡片结构接入现有应用动画开关（持久化的逆向 reduced_motion），关闭时原版节奏行隐藏、命中相应设置搜索时保留禁用；鼠标、焦点 Enter/Space 可操作，Space 不触发播放器。全局动效节奏缩放仍待接入；原版 60/90/120 Hz 已接正式 GPUI 动画请求和歌词跟随滚动调度，立即生效、重启及原 general 分类备份/恢复保留。此设置不限制音频、输入、resize 或必要布局重绘，也不修改显示器刷新率。正式后端见 #94；实际 Windows 高刷/硬件验收待完成。

### 任务栏播放进度（#95）

仍为原版 L807 `window.showTaskbarProgress`，默认 true（`src/qmlbridge/settings_schema.h:510`）；实现依据 `src/app/platform_settings.cpp:272–282`，不新增设置项。正式 Rust 使用 Windows ITaskbarList3 与实际播放器位置及状态，细则见 [Windows 验收](windows-local-acceptance.md#原版任务栏播放进度95)。非 Windows/初始化失败时原位明确不可用；Windows 真实 Shell 验收仍须实机执行。

### 字体（#98）

原版 `SettingsPage.qml:58–60,296–303,577`、`src/qmlbridge/settings_schema.h:465`、`AppShell.qml:250,257,262–267`。保留 `ui.fontFamily` / `SystemDefault` 默认选项以及系统实际字体族；由 GPUI 平台文本系统真实枚举（不把 GPUI 自动补加的后备字体名伪装为已安装）。正式 AppTheme 等价字体作用于主窗、设置、详情与工具提示；已迁移组件统一继承，不再强制使用与设置冲突的固定 Windows 字体。缺失的已保存字体按原版选择索引回退系统默认，不擅自覆盖原值。未新增设置，详情见 [Windows 验收](windows-local-acceptance.md#原版全局字体98)。

### 全局纯色背景与取色器（#93、#100）

基准仍为固定原版 `SettingsPage.qml:850–856`、`GlobalBackground.qml`、`ColorPickerPopup.qml`、`BackgroundContrast` 与 `AppTheme.qml`。背景类型保持原序 AutoCover / Image / Color / Video / Wallpaper，不增加任何设置项；Color 模式显示原颜色选择行并禁用原模糊度；颜色导入采用精确 RGBA，默认 #c8bad9，遮罩 0–100%、默认 0。原版独立播放详情背景不受此设置影响。主窗口使用一个共享背景层，原透明颜色在原浅/深底色上合成，再覆盖黑色遮罩；按原亮度阈值投影主画布文字对比度，独立设置及弹窗保留主题。颜色层使用 150 ms 原版时长，已启用减弱动效时直接应用。颜色及遮罩经现有设置存储持久化。AutoCover 已接正式当前歌曲封面（本地嵌入/目录封面、已验证的在线目录封面），原模糊度 0–192 px 与黑遮罩实时生效并持久化；未自定义模糊时保留原 round(主窗口宽度 × .03) 默认值。封面变更使用原 GlobalBackground.qml 的 500 ms [0.645,0.045,0.355,1] 交叉淡入，减弱动效时立即切换；窗口尺寸或模糊参数变更时才重新准备同一背景层，不在拖动中重复启动封面切换动效，滚动不重复计算全窗口模糊，停止或封面缺失回退到主题底色。浮岛材质保留真实 GPU 背景采样，控件对比度依据背景适配。Image 接入原自选图片：原版默认背景 SVG 与 128 px 细颗粒 SVG 原样复用，颗粒按原 .018 opacity 覆盖在清晰/模糊背景后、黑遮罩前；已有 GPU 图集复用 512px 拼接瓦片。自选 JPG/JPEG、PNG、WebP、BMP 由系统文件选择器选择，检查真实格式并采用有界解码；本机路径只存本机，取消、无效文件与读取失败不覆盖现有选择。Image 共用原 background.blur（默认 56 px、0–192）与 mask，切歌不改自选图。Windows Video 已接原生 Media Foundation 本地视频静音循环、真实 GPU 视频模糊、原黑遮罩及对比度、窗口隐藏/详情/Mosaic 释放；Wallpaper 也接入原版 760×610 选择器、Steam 多库识别/指定目录/刷新/搜索、虚拟化真实本地预览与视频项目校验，支持原本地视频/图片项目解析（选择器仍只列视频项目），不执行场景/网页/应用壁纸。两种模式仅 Windows 提供正常设置入口；实际 Windows 发现、视频播放、视觉及功耗仍待本机验收。自选图云端实测 0 px→174 px 清晰/模糊、49% 遮罩、切歌/停止仍独立、不同模式分离参数与重启恢复；合成文件路径仅由隔离测试配置写入（云端系统文件选择器因缺少 Unix 会话总线而被 portal 拒绝，Windows 原生文件选择待本机实际验收）。真实 GPU 图集半 texel 采样边界修复消除高倍放大背景边缘白线。无个人图片、音乐或用户私有资料进入任务提交。

云端 Linux x64 / Rust 1.100.1 / GPUI Vulkan llvmpipe 正式程序复验：900×600 取色器和 640×420 小窗（往下滚动至快捷色并选中、往上恢复标题）、深浅主题、HEX/RGB 有效输入失焦时提交、无效输入回退、Alpha 滑动、ESC/外部点击关闭均实际操作。数值框修正过窄和左对齐问题，RGB 使用原居中规则，仍保留核心文本编辑/焦点语义；不将弹窗静态表面冒充最终液态玻璃。实际主画布像素：默认纯色 (200,186,217)，不透明黑色 (0,0,0)，黑色 Alpha 122 over 浅底 (128,128,129)，遮罩 50% (64,64,65)，自选色 #24364a 在深色主题的主曲库 (36,54,74)，遮罩 100% (0,0,0)，恢复 0% 时回到原输入像素；AutoCover 回退恢复正常主题且取色行隐藏。隔离配置退出/重启保存并恢复实际值；4 首合成静音 WAV 仅供曲库显示对照，深色/亮色主曲库和队列实际形成对比度，播放详情背景独立（未测试物理音频）。Windows GNU x64 完整链接通过，但未在 Windows 实机执行；无 Windows 实际功耗、GPU 帧时或 165 Hz 结论。

### 原版设置备份与恢复（#101 / #102）

固定原版 `SettingsTransferDialog.qml:1–80`、`AlertDialog.qml`、`SettingsCheckBox.qml`、`SettingsPage.qml:1150–1171`，以及 `src/qmlbridge/settings_transfer.cpp`、`settings_schema.h`（09e69cfe）。仍保留原 5 个设置/动作：导出设置、包含本机路径、导入设置、本机路径处理、恢复默认设置；未接通的两个路径控制原位显示待接入，未新增设置项。原 9 个分类、顺序、默认全选、空选错误、分类复选框 20×20/5 圆角、原导入 180px 纯文本预览、460px 弹窗和原 160/210ms 动效均保留；静态卡片临时使用原 RGB 的不透明表面，以避免无真实模糊时的底层文字重影。该表面不是最终 Liquid Glass。

正式后端读写原版 `ListenFree.Settings` / version 1 JSON，无整份 Meliora 配置直接序列化。当前可移植白名单最多 41 个原版键（基本4、资料库1、播放8、外观13、快捷键12、其他3；可用性会缩减，非全部原版备份项）。涵盖语言、实际本机字体、启动全屏、应用动画、资料库监听、播放/恢复/错误/模式/按键行为、任务栏进度、歌词、专辑布局、纯色背景及遮罩、外观模式、原快捷键及滚动记忆等；真实 Flow 尚未完成，保留原值及原有明确回退；AutoCover 自定义模糊度与遮罩已可通过原版键迁移，未自定义的模糊仍动态适配主窗口宽度。无本机有效字体时忽略该导入键，不原样显示不可信文本。Image 类型及 background.blur 是可移植设置，background.image 本机路径不导出、不导入（显式恢复外观默认时清空本机图片选择，但不删除原文件）；Windows 上 Video 类型及原模糊/遮罩参数可备份；本机 background.video 路径不导入或导出，恢复外观默认清空选择但不删除文件。Windows 上 Wallpaper 类型可备份，background.wallpaper 与 background.wallpaperFolder 仅本机持久化、不导出或导入，恢复外观默认清空选择不删除原文件；其余尚未接入的设置和其他本机路径不导出、不恢复/创建；下载、音源、备份路径相关剩余后端由后续任务接入。原版分类不删除；选择仅尚未接入项时明确报错，不伪造成功。

最多读取 2 MiB 文件；格式、分类归属、值类型/值域、ARGB、规范化快捷键及同作用域冲突均校验，未知键和本机路径不进入预览或变更。设置导入需预览并显式确认分类；恢复只应用选中分类已接入键，保留资料库目录/音乐文件、播放队列、账号凭据、音源脚本/授权、以及其他未选设置与底座内部配置。写入沿用正式配置的代际和文件外部改动校验，先原子写入成功再发布真实播放/扫描/电源/UI 新状态；保存失败不声称成功，旧防抖任务不能覆盖已确认的变更。导出仅新 .json 文件，同目录临时写入并同步、原子无覆盖发布；已有文件/活跃配置路径拒绝，不改目标文件。普通平台使用 GPUI 系统原生文件对话框；仅在系统文件选择器报错时，使用同一明确文件选择流程的本机绝对路径输入（无新设置/正常 Windows 路径不变）。

实测 Linux x64 / Rust 1.100.1 / GPUI Vulkan llvmpipe：900×600 导出/导入分类对话框和 640×420 导入预览滚动至确认按钮；实际从设置页关闭应用动画、选择基本分类导出 4 个真实设置到全新 JSON、恢复该分类默认（动画重新开启）、另行切为深色主题、导入先预览再确认（应用动画关闭，深色主题仍保持）、正常退出/重启后真实设置界面仍为深色且动画关闭。用独立合成异常备份确认原始路径/令牌被忽略且预览只显示 1 个允许键；去掉全部 9 个分类的确认操作显示原错误，Escape 取消不修改设置。实际重复导出至已存在文件被拒绝，原文件字节一致。Linux 缺可用系统文件选择服务，原生路径未验收；真实文件 I/O 经仅错误时的本机路径选择回退完成，非模拟文件。没有私人音乐、脚本或凭据。Windows 用户机原生文件选择、MSVC 构建及运行仍需独立验收。

### 原版动效节奏 Elegant / Bright（#94）

接通原有 `ui.motionStyle`，不增加配置行、档位或主题。默认 Elegant，
Bright 严格使用 `AppTheme.qml:82–86` 的 `round(baseMs * 0.72)`。
原版设置保存、旧配置缺字段时默认值、备份导入/恢复仅接受 Elegant/Bright。

正式浮岛的 280ms 变形、音量胶囊 220/170ms、详情共享元素 720ms
及左侧队列 220ms、导航侧栏、背景颜色淡入、通用悬停和歌单按钮
应用同一设置；新目标在事件时固定该次时长，避免切换节奏时动画跳变。
已迁移的在线搜索、发现、在线收藏、广播、拼贴、右键菜单、元数据匹配、
音源管理、账户弹窗、快捷键及设置滑块/取色/备份对话框均接收真实的
Bright/Elegant 值，而非写死 Elegant。关闭动效仍直接收敛。歌词实际
字级时间、歌词弹簧与音频播放时间不由此项改速；原 QML 的明确固定时长
和非装饰性延迟也不被全局乘数覆盖。Windows 实机动态视觉和刷新性能待验证。

### 用户授权的刷新率「无上限」第四档（2026-12-26）

原 60 / 90 / 120 Hz 档位及 60 Hz 默认值不变。第四档使用独立
`Unlimited` 持久化值，不用 0 Hz 或伪造 165 Hz 数字。正式 GPUI
启动、即时设置变更及备份恢复都把该值映射到动画软件上限
`None`：有等待的动画随原平台帧回调，不额外节流；空闲不产生动画，
后台省电和温控防护不变，不改变显示器刷新率或音频时钟。
正常宽度保留四个同尺寸按钮，窄窗口按原顺序两行以免标签被挤掉。

2026-12-26：原版 SettingsPage.qml:1211 `search.focusOnLaunch` 已接入真实 `InterfaceSettings` 持久化（默认关闭）、主窗首次实际激活后的一次性焦点调度（等待布局、启动弹窗时不抢焦）、原版备份 Other 分类。用户配置的聚焦搜索快捷键使用当前实际路由搜索，既有独立跨库搜索不变；未增加新设置项。
