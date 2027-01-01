//! Direct semantic rows from pinned original SettingsPage.qml. No runtime QML translation.
use super::listenfree_shell_layout::SettingsCategory;
#[derive(Clone, Copy)]
pub(super) struct L(pub &'static str, pub &'static str);
impl L {
    pub(super) fn get(self, zh: bool) -> &'static str {
        if zh { self.0 } else { self.1 }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Toggle,
    Select,
    Check,
    Action,
    Info,
    Slider,
    Shortcut,
}
pub(super) struct OptionSpec {
    pub value: &'static str,
    pub label: L,
}
pub(super) struct RowSpec {
    pub key: &'static str,
    pub title: L,
    pub detail: L,
    pub kind: Kind,
    pub options: &'static [OptionSpec],
    pub initial: L,
    pub conditional: &'static str,
}
pub(super) struct Group {
    pub category: SettingsCategory,
    pub title: L,
    pub rows: &'static [RowSpec],
}
pub(super) const GROUPS: &[Group] = &[
    Group {
        category: SettingsCategory::General,
        title: L("语言与启动", "Language and startup"),
        rows: &[
            RowSpec {
                key: "ui.language",
                title: L("语言", "Language"),
                detail: L(
                    "立即切换界面文字，不改变技术键。",
                    "Switch interface language immediately; technical keys stay the same.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "ZhCn",
                        label: L("简体中文", "简体中文"),
                    },
                    OptionSpec {
                        value: "EnUs",
                        label: L("English", "English"),
                    },
                ],
                initial: L("简体中文", "简体中文"),
                conditional: "",
            },
            RowSpec {
                key: "ui.fontFamily",
                title: L("字体", "Font"),
                detail: L(
                    "选择本机安装的字体，立即应用。",
                    "Choose an installed font and apply it immediately.",
                ),
                kind: Kind::Select,
                options: &[],
                initial: L("系统默认", "System default"),
                conditional: "",
            },
            RowSpec {
                key: "app.launchAtLogin",
                title: L("登录时启动", "Launch at login"),
                detail: L(
                    "登录 Windows 后启动 ListenFree。",
                    "Start ListenFree when you sign in to Windows.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "window.startInFullScreen",
                title: L("启动时全屏", "Launch in full screen"),
                detail: L("仅影响下次启动。", "Takes effect on the next launch."),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::General,
        title: L("显示设置", "Display settings"),
        rows: &[
            RowSpec {
                key: "ui.motionEnabled",
                title: L("应用动画", "Interface animations"),
                detail: L(
                    "关闭后组件立即切换；开启后可选择动效节奏。",
                    "Turn off for instant transitions; turn on to choose a motion style.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "ui.motionStyle",
                title: L("动效节奏", "Motion style"),
                detail: L(
                    "关闭后组件立即切换；开启后可选择动效节奏。",
                    "Turn off for instant transitions; turn on to choose a motion style.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Elegant",
                        label: L("优雅", "Elegant"),
                    },
                    OptionSpec {
                        value: "Bright",
                        label: L("明快", "Bright"),
                    },
                ],
                initial: L("优雅", "Elegant"),
                conditional: "",
            },
            RowSpec {
                key: "ui.refreshRateLimit",
                title: L("界面刷新率上限", "Frame rate limit"),
                detail: L(
                    "限制界面动画和歌词滚动的最高刷新率，不修改显示器设置。",
                    "Limit interface animation and lyric scrolling frame rates without changing display settings.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "60",
                        label: L("60 Hz", "60 Hz"),
                    },
                    OptionSpec {
                        value: "90",
                        label: L("90 Hz", "90 Hz"),
                    },
                    OptionSpec {
                        value: "120",
                        label: L("120 Hz", "120 Hz"),
                    },
                ],
                initial: L("60 Hz", "60 Hz"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Library,
        title: L("资料库概览", "Library overview"),
        rows: &[
            RowSpec {
                key: "overview.tracks",
                title: L("歌曲", "Tracks"),
                detail: L(
                    "当前资料库中的可搜索歌曲。",
                    "Searchable tracks in your library.",
                ),
                kind: Kind::Info,
                options: &[],
                initial: L("", ""),
                conditional: "",
            },
            RowSpec {
                key: "overview.folders",
                title: L("音乐目录", "Music folders"),
                detail: L(
                    "已经加入监控和扫描的文件夹。",
                    "Folders watched and scanned for music.",
                ),
                kind: Kind::Info,
                options: &[],
                initial: L("", ""),
                conditional: "",
            },
            RowSpec {
                key: "overview.index",
                title: L("索引状态", "Index status"),
                detail: L(
                    "最近一次资料库任务状态。",
                    "Status of the most recent library task.",
                ),
                kind: Kind::Info,
                options: &[],
                initial: L("", ""),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Library,
        title: L("音乐目录", "Music folders"),
        rows: &[
            RowSpec {
                key: "library.addFolder",
                title: L("添加音乐目录", "Add music folder"),
                detail: L(
                    "选择一个文件夹并递归扫描子目录。",
                    "Choose a folder and scan its subfolders recursively.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("添加", "Add"),
                conditional: "",
            },
            RowSpec {
                key: "library.autoWatch",
                title: L("自动监听音乐目录", "Watch music folders"),
                detail: L(
                    "下载或复制完成后，自动将已添加目录中的新音乐加入资料库。",
                    "Automatically import new music after downloads or copies finish in watched folders.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "library.removeFolder",
                title: L("音乐目录", "Music folders"),
                detail: L(
                    "移除后停止监控此目录，并从资料库索引中删除其歌曲。",
                    "Stop watching this folder and remove its tracks from the library index.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("移除", "Remove"),
                conditional: "",
            },
            RowSpec {
                key: "library.rescan",
                title: L("重新扫描资料库", "Rescan library"),
                detail: L(
                    "扫描所有已配置目录，也会重新加入仅从资料库移除的歌曲。",
                    "Scan all configured folders, including songs previously removed from the library only.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("扫描", "Scan"),
                conditional: "",
            },
            // User-authorized intelligent library addition, separate from
            // the original duplicate analyzer and with no automatic writes.
            RowSpec {
                key: "library.healthCheck",
                title: L("曲库健康检查", "Library health check"),
                detail: L(
                    "只读查看未登记歌手、专辑、封面、歌词和文件可访问性。",
                    "Inspect indexed artist, album, artwork, lyrics and file availability without changing files.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("检查", "Check"),
                conditional: "",
            },
            RowSpec {
                key: "library.analyzeDuplicates",
                title: L("合并重复歌曲", "Merge duplicate tracks"),
                detail: L(
                    "先按大小和完整哈希执行只读分析。",
                    "Analyze file sizes and full content hashes before making changes.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("检查", "Check"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Playback,
        title: L("启动与队列", "Startup and queue"),
        rows: &[
            RowSpec {
                key: "playback.autoPlayOnLaunch",
                title: L("启动后自动播放", "Play on launch"),
                detail: L(
                    "仅在恢复的队列中存在可播放歌曲时生效。",
                    "Requires playable tracks in the restored queue.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "playback.restorePosition",
                title: L("恢复播放位置", "Restore playback position"),
                detail: L(
                    "恢复队列、当前歌曲和进度。",
                    "Restore the queue, current track and playback position.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "playback.defaultMode",
                title: L("默认播放模式", "Default playback mode"),
                detail: L(
                    "浮岛运行时选择会同步覆盖此值。",
                    "Changes in the mini player also update this preference.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "LoopAll",
                        label: L("列表循环", "Repeat all"),
                    },
                    OptionSpec {
                        value: "Shuffle",
                        label: L("随机播放", "Shuffle"),
                    },
                    OptionSpec {
                        value: "LoopOne",
                        label: L("单曲循环", "Repeat one"),
                    },
                    OptionSpec {
                        value: "Endless",
                        label: L("无尽模式", "Endless mode"),
                    },
                    OptionSpec {
                        value: "StopAfterCurrent",
                        label: L("播完停止", "Stop after current"),
                    },
                ],
                initial: L("列表循环", "Repeat all"),
                conditional: "",
            },
            RowSpec {
                key: "playback.playActionBehavior",
                title: L("歌曲播放行为", "Song play action"),
                detail: L(
                    "双击歌曲或点击播放时，决定如何使用所在列表。",
                    "Choose how playing a song uses its current list.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "AppendToQueue",
                        label: L("加入到队列", "Add to queue"),
                    },
                    OptionSpec {
                        value: "ReplaceCurrentList",
                        label: L("切换到当前列表", "Switch to current list"),
                    },
                ],
                initial: L("加入到队列", "Add to queue"),
                conditional: "",
            },
            RowSpec {
                key: "playback.clearShuffleHistory",
                title: L(
                    "随机播放后清理历史",
                    "Clear shuffle history after each cycle",
                ),
                detail: L(
                    "一轮播放后重新随机；关闭则保留本轮随机顺序。",
                    "Reshuffle after each cycle. Turn off to keep the current shuffle order.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Playback,
        title: L("音频输出", "Audio output"),
        rows: &[
            RowSpec {
                key: "audio.outputDeviceId",
                title: L("输出设备", "Output device"),
                detail: L(
                    "设备消失时回退到系统默认。",
                    "Fall back to the system default if the device is unavailable.",
                ),
                kind: Kind::Select,
                options: &[OptionSpec {
                    value: "default",
                    label: L("系统默认", "System default"),
                }],
                initial: L("系统默认", "System default"),
                conditional: "",
            },
            RowSpec {
                key: "audio.pauseOnDeviceRemoval",
                title: L("设备断开时暂停", "Pause when device disconnects"),
                detail: L(
                    "仅作用于选定的非默认设备。",
                    "Applies to the selected non-default device.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "playback.preventSystemSleep",
                title: L("播放时防止系统休眠", "Prevent sleep during playback"),
                detail: L(
                    "暂停和停止时释放系统请求。",
                    "Allow sleep when playback is paused or stopped.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "window.showTaskbarProgress",
                title: L("任务栏显示播放进度", "Show progress on taskbar"),
                detail: L(
                    "不影响浮岛进度条。",
                    "Does not affect the mini player's progress bar.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Playback,
        title: L("音质与播放错误", "Quality and playback errors"),
        rows: &[
            RowSpec {
                key: "playback.transition.smart",
                title: L("智能过渡", "Smart transitions"),
                detail: L(
                    "分析近静音尾部并平滑衔接；连续专辑、直播及不兼容格式保留普通播放。",
                    "Analyze near-silent tails and blend tracks; preserve continuous albums, live streams and incompatible formats.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "playback.quality",
                title: L("在线播放音质", "Streaming quality"),
                detail: L(
                    "优先请求所选音质；当前音源不支持时使用可用音质。",
                    "Prefer the selected quality and fall back to a quality supported by the source.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "flac",
                        label: L("无损 FLAC", "Lossless FLAC"),
                    },
                    OptionSpec {
                        value: "320k",
                        label: L("高品质 320k", "High quality 320k"),
                    },
                    OptionSpec {
                        value: "128k",
                        label: L("标准 128k", "Standard 128k"),
                    },
                ],
                initial: L("无损 FLAC", "Lossless FLAC"),
                conditional: "",
            },
            RowSpec {
                key: "playback.skipOnError",
                title: L("播放错误时自动跳过", "Skip playback errors"),
                detail: L(
                    "连续五首失败后停止并汇总错误。",
                    "Stop and report errors after five consecutive failures.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Appearance,
        title: L("播放详情与应用背景", "Now Playing and app background"),
        rows: &[
            RowSpec {
                key: "appearance.mode",
                title: L("主题模式", "Theme mode"),
                detail: L(
                    "跟随系统、浅色或深色。",
                    "Use system, light or dark appearance.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "System",
                        label: L("跟随系统", "System"),
                    },
                    OptionSpec {
                        value: "Light",
                        label: L("浅色", "Light"),
                    },
                    OptionSpec {
                        value: "Dark",
                        label: L("深色", "Dark"),
                    },
                ],
                initial: L("跟随系统", "System"),
                conditional: "",
            },
            RowSpec {
                key: "nowPlaying.playerStyle",
                title: L("播放器样式", "Player style"),
                detail: L(
                    "经典保留方形封面；满溢铺满左侧封面；唱片以右上旋转黑胶与环形进度条呈现。",
                    "Classic keeps square artwork; Overflow fills the left side; Vinyl displays a spinning record with a circular progress ring.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Classic",
                        label: L("经典", "Classic"),
                    },
                    OptionSpec {
                        value: "Overflow",
                        label: L("满溢", "Overflow"),
                    },
                    OptionSpec {
                        value: "Vinyl",
                        label: L("唱片", "Vinyl"),
                    },
                ],
                initial: L("经典", "Classic"),
                conditional: "",
            },
            RowSpec {
                key: "appearance.dynamicArtworkEnabled",
                title: L("动态封面", "Animated artwork"),
                detail: L(
                    "播放详情使用动态封面；不可用时显示静态封面。",
                    "Use animated artwork in Now Playing, with a static fallback.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "appearance.albumLayout",
                title: L("专辑页样式", "Album layout"),
                detail: L(
                    "轮转、网格或可拖拽的拼窗；搜索专辑默认使用网格。",
                    "Cover flow, grid or draggable mosaic; search albums use grid.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Flow",
                        label: L("轮转", "Cover flow"),
                    },
                    OptionSpec {
                        value: "Grid",
                        label: L("网格", "Grid"),
                    },
                    OptionSpec {
                        value: "Mosaic",
                        label: L("拼窗", "Mosaic"),
                    },
                ],
                initial: L("轮转", "Cover flow"),
                conditional: "",
            },
            RowSpec {
                key: "nowPlaying.backgroundStyle",
                title: L("播放详情背景样式", "Now Playing background"),
                detail: L(
                    "适用于经典与唱片播放器；满溢自动使用封面模糊背景。",
                    "Applies to Classic and Vinyl; Overflow automatically uses blurred artwork.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "SolidMaterial",
                        label: L("纯色", "Solid color"),
                    },
                    OptionSpec {
                        value: "BlurredArtwork",
                        label: L("模糊背景", "Blurred artwork"),
                    },
                    OptionSpec {
                        value: "DynamicFlow",
                        label: L("动态流转", "Flowing artwork"),
                    },
                ],
                initial: L("纯色", "Solid color"),
                conditional: "",
            },
            RowSpec {
                key: "background.type",
                title: L("背景类型", "Background type"),
                detail: L(
                    "应用于主界面，不影响播放详情背景。",
                    "Applies to the main interface. Now Playing uses its own background.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "AutoCover",
                        label: L("自动封面", "Album artwork"),
                    },
                    OptionSpec {
                        value: "Image",
                        label: L("自选图片", "Custom image"),
                    },
                    OptionSpec {
                        value: "Color",
                        label: L("自选颜色", "Custom color"),
                    },
                    OptionSpec {
                        value: "Video",
                        label: L("本地视频", "Local video"),
                    },
                    OptionSpec {
                        value: "Wallpaper",
                        label: L("Wallpaper Engine", "Wallpaper Engine"),
                    },
                ],
                initial: L("自动封面", "Album artwork"),
                conditional: "",
            },
            RowSpec {
                key: "background.chooseImage",
                title: L("背景图片", "Background image"),
                detail: L(
                    "默认使用细颗粒渐变，也可选择本地图片。",
                    "Use the subtle grain gradient or choose a local image.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("选择图片", "Choose image"),
                conditional: "Image",
            },
            RowSpec {
                key: "background.chooseColor",
                title: L("背景颜色", "Background color"),
                detail: L("选择喜欢的颜色。", "Choose your preferred color."),
                kind: Kind::Action,
                options: &[],
                initial: L("选择颜色", "Choose color"),
                conditional: "Color",
            },
            RowSpec {
                key: "background.chooseVideo",
                title: L("背景视频", "Background video"),
                detail: L(
                    "选择本地视频，静音循环播放。",
                    "Choose a local muted looping video.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("选择视频", "Choose video"),
                conditional: "Video",
            },
            RowSpec {
                key: "background.chooseWallpaper",
                title: L("Wallpaper 壁纸", "Wallpaper"),
                detail: L(
                    "自动查找已下载的视频壁纸，点击预览即可选择。",
                    "Find downloaded video wallpapers and choose from a preview.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("选择壁纸", "Choose wallpaper"),
                conditional: "Wallpaper",
            },
            RowSpec {
                key: "background.autoBlurPx",
                title: L("背景模糊度", "Background blur"),
                detail: L(
                    "0 px 为清晰；自动封面默认随窗口大小适配。",
                    "0 px is sharp. Album artwork blur scales with the window by default.",
                ),
                kind: Kind::Slider,
                options: &[],
                initial: L("0–192 px，自动适配", "0–192 px, automatic"),
                conditional: "",
            },
            RowSpec {
                key: "background.mask",
                title: L("遮罩透明度", "Overlay opacity"),
                detail: L(
                    "黑色遮罩的不透明度，0% 完全透明。",
                    "Black overlay opacity. 0% is fully transparent.",
                ),
                kind: Kind::Slider,
                options: &[],
                initial: L("0%（0–100）", "0% (0–100)"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Appearance,
        title: L("歌词", "Lyrics"),
        rows: &[
            RowSpec {
                key: "lyrics.textSize",
                title: L("歌词字号", "Lyric font size"),
                detail: L(
                    "主歌词 16–48 px，翻译按比例缩放。",
                    "Main lyrics: 16–48 px. Translations scale proportionally.",
                ),
                kind: Kind::Slider,
                options: &[],
                initial: L("28 px（16–48）", "28 px (16–48)"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.alignment",
                title: L("歌词对齐", "Lyric alignment"),
                detail: L(
                    "设置 Now Playing 中的歌词行对齐。",
                    "Set lyric alignment in Now Playing.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Left",
                        label: L("左对齐", "Left aligned"),
                    },
                    OptionSpec {
                        value: "Center",
                        label: L("居中", "Center"),
                    },
                    OptionSpec {
                        value: "Right",
                        label: L("右对齐", "Right aligned"),
                    },
                ],
                initial: L("居中", "Center"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.currentLineAnchor",
                title: L("当前歌词位置", "Current line position"),
                detail: L(
                    "当前行在歌词视口中的锚点。",
                    "The active line's anchor in the lyrics viewport.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Center",
                        label: L("居中", "Center"),
                    },
                    OptionSpec {
                        value: "Upper",
                        label: L("偏上", "Upper"),
                    },
                    OptionSpec {
                        value: "Lower",
                        label: L("偏下", "Lower"),
                    },
                ],
                initial: L("居中", "Center"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.currentLineScaleEnabled",
                title: L("强调当前歌词", "Emphasize current line"),
                detail: L("只调整缩放和字重。", "Adjusts scale and font weight."),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.inactiveBlurEnabled",
                title: L("模糊非当前歌词", "Blur inactive lines"),
                detail: L(
                    "性能降级时使用透明度替代。",
                    "Use opacity instead when rendering performance is limited.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.inactiveBlurStrength",
                title: L("歌词模糊强度", "Lyric blur strength"),
                detail: L(
                    "只影响非当前歌词，100% 为原版强度。",
                    "Applies to inactive lines. 100% matches the original blur.",
                ),
                kind: Kind::Slider,
                options: &[],
                initial: L("100%", "100%"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.springScrollingEnabled",
                title: L("弹性滚动", "Spring scrolling"),
                detail: L(
                    "关闭界面动画后自动禁用。",
                    "Disabled automatically when interface animations are off.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.showTranslation",
                title: L("显示翻译", "Show translations"),
                detail: L(
                    "无翻译时不显示空行。",
                    "Hide translation lines when unavailable.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.showRomanization",
                title: L("显示罗马音", "Show romanization"),
                detail: L(
                    "无罗马音时不显示空行。",
                    "Hide romanization lines when unavailable.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.secondaryLineOrder",
                title: L("辅助歌词顺序", "Secondary lyric order"),
                detail: L(
                    "翻译和罗马音都开启时可选。",
                    "Available when both translation and romanization are enabled.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "TranslationFirst",
                        label: L("翻译优先", "Translation first"),
                    },
                    OptionSpec {
                        value: "RomanizationFirst",
                        label: L("罗马音优先", "Romanization first"),
                    },
                ],
                initial: L("翻译优先", "Translation first"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.chineseConversion",
                title: L("中文转换", "Chinese conversion"),
                detail: L(
                    "只转换显示文本，不改写标签。",
                    "Converts displayed text without changing file tags.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Off",
                        label: L("关闭", "Off"),
                    },
                    OptionSpec {
                        value: "Simplified",
                        label: L("转简体", "Simplified"),
                    },
                    OptionSpec {
                        value: "Traditional",
                        label: L("转繁体", "Traditional"),
                    },
                ],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.wordTimingEnabled",
                title: L("逐字歌词", "Word-by-word lyrics"),
                detail: L(
                    "无逐字数据时自动回退逐行显示。",
                    "Use line-by-line lyrics when word timing is unavailable.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.karaokeEnabled",
                title: L("卡拉 OK 高亮", "Karaoke highlighting"),
                detail: L("逐字时间存在时生效。", "Requires word timing data."),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "lyrics.glowColor",
                title: L("歌词高亮颜色", "Lyric highlight color"),
                detail: L(
                    "高亮歌词字体与泛光颜色：黑白或跟随封面主题色。",
                    "Active lyric text and glow color: monochrome or album theme color.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Monochrome",
                        label: L("黑白", "Monochrome"),
                    },
                    OptionSpec {
                        value: "ThemeAccent",
                        label: L("主题色", "Theme color"),
                    },
                ],
                initial: L("黑白", "Monochrome"),
                conditional: "",
            },
            RowSpec {
                key: "appearance.controlAccentColor",
                title: L("控件主题色", "Control accent color"),
                detail: L(
                    "播放按钮、进度条、音量条等控件高亮颜色：黑白或跟随主题色。",
                    "Play button, progress bar and volume accent color: monochrome or theme color.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "ThemeAccent",
                        label: L("主题色", "Theme color"),
                    },
                    OptionSpec {
                        value: "Monochrome",
                        label: L("黑白", "Monochrome"),
                    },
                ],
                initial: L("主题色", "Theme color"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Downloads,
        title: L("文件保存", "File saving"),
        rows: &[
            RowSpec {
                key: "download.enabled",
                title: L("启用下载", "Enable downloads"),
                detail: L(
                    "关闭时不接受新任务，现有任务继续完成。",
                    "When disabled, existing tasks finish but new downloads are not accepted.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.folder",
                title: L("下载目录", "Download folder"),
                detail: L(
                    "选择用于保存在线歌曲的文件夹。",
                    "Choose a folder for downloaded music.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("选择", "Choose"),
                conditional: "",
            },
            RowSpec {
                key: "download.fileNameTemplate",
                title: L("文件命名", "File naming"),
                detail: L(
                    "非法文件名字符将自动替换。",
                    "Invalid filename characters are replaced automatically.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "TitleArtist",
                        label: L("歌曲名 - 艺术家", "Title - Artist"),
                    },
                    OptionSpec {
                        value: "ArtistTitle",
                        label: L("艺术家 - 歌曲名", "Artist - Title"),
                    },
                    OptionSpec {
                        value: "TitleOnly",
                        label: L("仅歌曲名", "Title only"),
                    },
                ],
                initial: L("歌曲名 - 艺术家", "Title - Artist"),
                conditional: "",
            },
            RowSpec {
                key: "download.maxConcurrent",
                title: L("同时下载数", "Concurrent downloads"),
                detail: L(
                    "修改只影响后续调度。",
                    "Applies to subsequently scheduled downloads.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "1",
                        label: L("1", "1"),
                    },
                    OptionSpec {
                        value: "2",
                        label: L("2", "2"),
                    },
                    OptionSpec {
                        value: "3",
                        label: L("3", "3"),
                    },
                    OptionSpec {
                        value: "4",
                        label: L("4", "4"),
                    },
                    OptionSpec {
                        value: "5",
                        label: L("5", "5"),
                    },
                    OptionSpec {
                        value: "6",
                        label: L("6", "6"),
                    },
                ],
                initial: L("1", "1"),
                conditional: "",
            },
            RowSpec {
                key: "download.existingFilePolicy",
                title: L("同名文件处理", "Existing files"),
                detail: L(
                    "覆盖前仍会验证目标是普通文件。",
                    "Verify that the target is a regular file before overwriting.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Skip",
                        label: L("跳过", "Skip"),
                    },
                    OptionSpec {
                        value: "AutoRename",
                        label: L("自动重命名", "Rename automatically"),
                    },
                    OptionSpec {
                        value: "Overwrite",
                        label: L("覆盖", "Overwrite"),
                    },
                ],
                initial: L("跳过", "Skip"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Downloads,
        title: L("歌词文件", "Lyrics files"),
        rows: &[
            RowSpec {
                key: "download.lyrics.externalFile",
                title: L("保存独立歌词文件", "Save separate lyrics file"),
                detail: L(
                    "额外生成 LRC，内嵌歌词仍会写入。",
                    "Create an additional LRC file while still embedding lyrics.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "download.lyrics.encoding",
                title: L("歌词编码", "Lyric encoding"),
                detail: L("只影响独立歌词文件。", "Applies to separate lyrics files."),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Utf8",
                        label: L("UTF-8", "UTF-8"),
                    },
                    OptionSpec {
                        value: "Gbk",
                        label: L("GBK", "GBK"),
                    },
                ],
                initial: L("UTF-8", "UTF-8"),
                conditional: "",
            },
            RowSpec {
                key: "download.lyrics.content.Original",
                title: L("原文", "Original"),
                detail: L("写入可用的原文歌词。", "Save available original lyrics."),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.lyrics.content.Translation",
                title: L("翻译", "Translation"),
                detail: L(
                    "无翻译数据时自动跳过。",
                    "Skip translations when unavailable.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.lyrics.content.Romanization",
                title: L("罗马音", "Romanization"),
                detail: L(
                    "无罗马音数据时自动跳过。",
                    "Skip romanization when unavailable.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "download.lyrics.content.WordTiming",
                title: L("逐字信息", "Word timing data"),
                detail: L(
                    "保留可用的逐字时间数据。",
                    "Keep available word timing data.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Downloads,
        title: L("嵌入音频文件", "Embed in audio file"),
        rows: &[
            RowSpec {
                key: "download.embedContent.Artwork",
                title: L("封面", "Artwork"),
                detail: L(
                    "格式不支持时自动跳过。",
                    "Skip when the format does not support it.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.embedContent.Lyrics",
                title: L("歌词", "Lyrics"),
                detail: L(
                    "内容受上方歌词内容选项控制。",
                    "Uses the lyric content options above.",
                ),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.embedContent.Artist",
                title: L("艺术家", "Artists"),
                detail: L("写入可用的艺术家标签。", "Embed the available artist tag."),
                kind: Kind::Check,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "download.embedContent.Album",
                title: L("专辑", "Albums"),
                detail: L("写入可用的专辑标签。", "Embed the available album tag."),
                kind: Kind::Check,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "download.tryAlternateSource",
                title: L("尝试其他音源", "Try alternate sources"),
                detail: L(
                    "解析失败时依次尝试已导入的其他音源，不切换当前播放音源。",
                    "Try other imported sources on failure without changing the active playback source.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Sources,
        title: L("音源选择与管理", "Source selection and management"),
        rows: &[RowSpec {
            key: "source.manage",
            title: L("当前音源", "Current source"),
            detail: L(
                "同一时间最多选择一个音源，切换请进入音源管理。",
                "One source can be active at a time. Switch in Source Manager.",
            ),
            kind: Kind::Action,
            options: &[],
            initial: L("音源管理", "Source Manager"),
            conditional: "",
        }],
    },
    Group {
        category: SettingsCategory::Sources,
        title: L("来源显示", "Provider display"),
        rows: &[RowSpec {
            key: "source.nameStyle",
            title: L("来源名称", "Provider names"),
            detail: L(
                "只改变网易云、酷我等来源显示文字。",
                "Changes the display names of music providers.",
            ),
            kind: Kind::Select,
            options: &[
                OptionSpec {
                    value: "Original",
                    label: L("原名", "Original names"),
                },
                OptionSpec {
                    value: "Alias",
                    label: L("别名", "Aliases"),
                },
            ],
            initial: L("别名", "Aliases"),
            conditional: "",
        }],
    },
    Group {
        category: SettingsCategory::Accounts,
        title: L("网易云音乐", "NetEase Cloud Music"),
        rows: &[RowSpec {
            key: "account.netease.inputCookie",
            title: L("当前账号：未登录", "Current account: signed out"),
            detail: L(
                "Cookie 只交给后端凭据服务验证与保存。",
                "Cookies are verified and saved by the credential service.",
            ),
            kind: Kind::Action,
            options: &[],
            initial: L("登录", "Log in"),
            conditional: "",
        }],
    },
    Group {
        category: SettingsCategory::Accounts,
        title: L("哔哩哔哩", "Bilibili"),
        rows: &[
            RowSpec {
                key: "account.bilibili.inputCookie",
                title: L("当前账号：未登录", "Current account: signed out"),
                detail: L(
                    "Cookie 只交给后端凭据服务验证与保存。",
                    "Cookies are verified and saved by the credential service.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("登录", "Log in"),
                conditional: "",
            },
            RowSpec {
                key: "account.bilibili.sourceEnabled",
                title: L("将哔哩哔哩纳入音源", "Include Bilibili sources"),
                detail: L(
                    "发现页可搜索 B 站歌曲与歌单，多 P 视频作为歌单，不提供专辑。",
                    "Search Bilibili tracks and playlists; multipart videos are playlists, without albums.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Shortcuts,
        title: L("应用内快捷键", "Application shortcuts"),
        rows: &[
            RowSpec {
                key: "shortcuts.application.enabled",
                title: L("启用应用内快捷键", "Enable application shortcuts"),
                detail: L(
                    "仅 ListenFree 获得焦点时生效。",
                    "Active when ListenFree has focus.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.playPause",
                title: L("播放/暂停", "Play / Pause"),
                detail: L(
                    "单击录入组合键，可清空。",
                    "Click to record a shortcut, or clear the binding.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+F5", "Ctrl+F5"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.previous",
                title: L("上一首", "Previous"),
                detail: L(
                    "单击录入组合键，可清空。",
                    "Click to record a shortcut, or clear the binding.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Left", "Ctrl+Left"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.next",
                title: L("下一首", "Next"),
                detail: L(
                    "单击录入组合键，可清空。",
                    "Click to record a shortcut, or clear the binding.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Right", "Ctrl+Right"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.focusSearch",
                title: L("聚焦搜索", "Focus search"),
                detail: L(
                    "单击录入组合键，可清空。",
                    "Click to record a shortcut, or clear the binding.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("F1", "F1"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.back",
                title: L("返回", "Back"),
                detail: L(
                    "关闭弹窗、退出沉浸式，或将正在播放缩回迷你播放器。",
                    "Close dialogs, exit immersive mode or shrink Now Playing.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Esc", "Esc"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.volumeUp",
                title: L("提高音量", "Volume up"),
                detail: L("默认 Ctrl+Up，可清空。", "Default: Ctrl+Up. Can be cleared."),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Up", "Ctrl+Up"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.application.volumeDown",
                title: L("降低音量", "Volume down"),
                detail: L("默认 Ctrl+Down，可清空。", "Default: Ctrl+Down. Can be cleared."),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Down", "Ctrl+Down"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.resetDefaults",
                title: L("恢复默认快捷键", "Reset shortcuts"),
                detail: L(
                    "重置前将使用统一确认弹窗。",
                    "A confirmation is required before resetting.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("重置", "Reset"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Shortcuts,
        title: L("全局快捷键", "Global shortcuts"),
        rows: &[
            RowSpec {
                key: "shortcuts.global.enabled",
                title: L("启用全局快捷键", "Enable global shortcuts"),
                detail: L(
                    "关闭后不会向 Windows 注册组合键。",
                    "Disable global shortcut registration in Windows.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.playPause",
                title: L("播放/暂停", "Play / Pause"),
                detail: L(
                    "默认 Ctrl+Alt+F5，可清空。",
                    "Default: Ctrl+Alt+F5. Can be cleared.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Alt+F5", "Ctrl+Alt+F5"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.previous",
                title: L("上一首", "Previous"),
                detail: L(
                    "默认 Ctrl+Alt+Left，可清空。",
                    "Default: Ctrl+Alt+Left. Can be cleared.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Alt+Left", "Ctrl+Alt+Left"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.next",
                title: L("下一首", "Next"),
                detail: L(
                    "默认 Ctrl+Alt+Right，可清空。",
                    "Default: Ctrl+Alt+Right. Can be cleared.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Alt+Right", "Ctrl+Alt+Right"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.volumeUp",
                title: L("提高音量", "Volume up"),
                detail: L(
                    "默认 Ctrl+Alt+Up，可清空。",
                    "Default: Ctrl+Alt+Up. Can be cleared.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Alt+Up", "Ctrl+Alt+Up"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.volumeDown",
                title: L("降低音量", "Volume down"),
                detail: L(
                    "默认 Ctrl+Alt+Down，可清空。",
                    "Default: Ctrl+Alt+Down. Can be cleared.",
                ),
                kind: Kind::Shortcut,
                options: &[],
                initial: L("Ctrl+Alt+Down", "Ctrl+Alt+Down"),
                conditional: "",
            },
            RowSpec {
                key: "shortcuts.global.resetDefaults",
                title: L("恢复默认快捷键", "Reset shortcuts"),
                detail: L("只重置全局快捷键分组。", "Reset global shortcuts only."),
                kind: Kind::Action,
                options: &[],
                initial: L("重置", "Reset"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Backup,
        title: L("导出与导入", "Export and import"),
        rows: &[
            RowSpec {
                key: "settingsBackup.export",
                title: L("导出设置", "Export settings"),
                detail: L(
                    "不包含账号凭据、缓存、队列和播放位置。",
                    "Excludes credentials, caches, queue and playback position.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("导出", "Export"),
                conditional: "",
            },
            RowSpec {
                key: "settingsBackup.includeDevicePaths",
                title: L("包含本机路径", "Include device paths"),
                detail: L(
                    "包含音乐目录和下载目录。",
                    "Include library and download folders.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "settingsBackup.import",
                title: L("导入设置", "Import settings"),
                detail: L(
                    "预览后再应用有效设置。",
                    "Preview the backup before applying valid settings.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("导入", "Import"),
                conditional: "",
            },
            RowSpec {
                key: "settingsBackup.devicePathHandling",
                title: L("本机路径处理", "Device path handling"),
                detail: L(
                    "导入时忽略或创建缺失目录。",
                    "Ignore device paths or create missing folders on import.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Ignore",
                        label: L("忽略", "Ignore"),
                    },
                    OptionSpec {
                        value: "Create",
                        label: L("创建路径", "Create folders"),
                    },
                ],
                initial: L("忽略", "Ignore"),
                conditional: "",
            },
            RowSpec {
                key: "settings.resetDefaults",
                title: L("恢复默认设置", "Reset settings"),
                detail: L(
                    "只重置所选分类，不影响音乐文件。",
                    "Reset the selected categories while preserving music files.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("选择分类", "Select category"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Other,
        title: L("窗口与托盘", "Window and tray"),
        rows: &[
            RowSpec {
                key: "window.closeAction",
                title: L("关闭按钮行为", "Close button action"),
                detail: L(
                    "选择点击关闭按钮时直接退出或最小化到托盘；托盘关闭时直接退出。",
                    "Choose whether closing quits directly or minimizes to tray; quits when the tray icon is disabled.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Quit",
                        label: L("退出应用", "Quit application"),
                    },
                    OptionSpec {
                        value: "MinimizeToTray",
                        label: L("最小化到托盘", "Minimize to tray"),
                    },
                ],
                initial: L("退出应用", "Quit application"),
                conditional: "",
            },
            RowSpec {
                key: "tray.enabled",
                title: L("系统托盘", "System tray"),
                detail: L("关闭后隐藏托盘图标。", "Hide the tray icon when disabled."),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
            RowSpec {
                key: "tray.iconStyle",
                title: L("托盘图标样式", "Tray icon style"),
                detail: L(
                    "托盘关闭时不可用。",
                    "Unavailable when the tray icon is disabled.",
                ),
                kind: Kind::Select,
                options: &[
                    OptionSpec {
                        value: "Auto",
                        label: L("自动", "Auto"),
                    },
                    OptionSpec {
                        value: "Light",
                        label: L("浅色", "Light"),
                    },
                    OptionSpec {
                        value: "Dark",
                        label: L("深色", "Dark"),
                    },
                ],
                initial: L("自动", "Auto"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Other,
        title: L("搜索与列表", "Search and lists"),
        rows: &[
            RowSpec {
                key: "search.focusOnLaunch",
                title: L("启动时聚焦搜索", "Focus search on launch"),
                detail: L(
                    "只影响主窗口首次获得焦点时。",
                    "Applies when the main window first receives focus.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("关闭", "Off"),
                conditional: "",
            },
            RowSpec {
                key: "list.rememberScrollPosition",
                title: L("记住列表位置", "Remember list positions"),
                detail: L(
                    "只记住浏览位置，不记住查询。",
                    "Remember browsing positions; search queries are not saved.",
                ),
                kind: Kind::Toggle,
                options: &[],
                initial: L("开启", "On"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::Other,
        title: L("缓存与索引", "Caches and index"),
        rows: &[
            RowSpec {
                key: "cache.resources.clear",
                title: L("封面与界面资源缓存", "Artwork and interface cache"),
                detail: L("不会删除内嵌封面。", "Embedded artwork is preserved."),
                kind: Kind::Action,
                options: &[],
                initial: L("清理", "Clean up"),
                conditional: "",
            },
            RowSpec {
                key: "library.clearIndex",
                title: L("清空资料库索引", "Clear library index"),
                detail: L(
                    "不删除音乐文件和监控目录。",
                    "Keeps music files and watched folders.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("清空", "Clear"),
                conditional: "",
            },
            RowSpec {
                key: "playlist.clearSavedLists",
                title: L("清空歌单收藏", "Clear saved playlists"),
                detail: L(
                    "不删除电台收藏、Queue、音乐文件或远端歌单。",
                    "Keeps radio favorites, queue, music files and remote playlists.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("清空", "Clear"),
                conditional: "",
            },
        ],
    },
    Group {
        category: SettingsCategory::About,
        title: L("应用信息", "Application information"),
        rows: &[
            RowSpec {
                key: "about.version",
                title: L("ListenFree", "ListenFree"),
                detail: L("Rust + GPUI", "Rust + GPUI"),
                kind: Kind::Info,
                options: &[],
                initial: L("", ""),
                conditional: "",
            },
            RowSpec {
                key: "diagnostics.copy",
                title: L("复制诊断信息", "Copy diagnostics"),
                detail: L(
                    "不会包含账号凭据和完整日志。",
                    "Excludes credentials and full logs.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("复制", "Copy"),
                conditional: "",
            },
            RowSpec {
                key: "updates.checkManually",
                title: L("检查软件更新", "Check for updates"),
                detail: L(
                    "检查 GitHub 新版本，可查看说明、下载并安装更新。",
                    "Check GitHub releases, review notes, download and install updates.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("检查", "Check"),
                conditional: "",
            },
            RowSpec {
                key: "updates.openReleasePage",
                title: L("打开下载页面", "Open download page"),
                detail: L(
                    "使用系统浏览器打开 GitHub Releases。",
                    "Open GitHub Releases in your browser.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("打开", "Open"),
                conditional: "",
            },
            RowSpec {
                key: "about.licenses",
                title: L("开源许可", "Open source licenses"),
                detail: L(
                    "查看项目与第三方依赖许可证。",
                    "View licenses for this application and its dependencies.",
                ),
                kind: Kind::Action,
                options: &[],
                initial: L("查看", "View"),
                conditional: "",
            },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_qml_default_booleans_are_preserved() {
        let rows = GROUPS.iter().flat_map(|g| g.rows).collect::<Vec<_>>();
        let on = [
            "ui.motionEnabled",
            "library.autoWatch",
            "playback.restorePosition",
            "playback.clearShuffleHistory",
            "audio.pauseOnDeviceRemoval",
            "playback.preventSystemSleep",
            "window.showTaskbarProgress",
            "playback.skipOnError",
            "appearance.dynamicArtworkEnabled",
            "lyrics.currentLineScaleEnabled",
            "lyrics.inactiveBlurEnabled",
            "lyrics.springScrollingEnabled",
            "lyrics.showTranslation",
            "lyrics.wordTimingEnabled",
            "lyrics.karaokeEnabled",
            "download.enabled",
            "download.lyrics.content.Original",
            "download.lyrics.content.Translation",
            "download.embedContent.Artwork",
            "download.embedContent.Lyrics",
            "download.embedContent.Artist",
            "download.tryAlternateSource",
            "shortcuts.application.enabled",
            "tray.enabled",
            "list.rememberScrollPosition",
        ];
        for row in rows {
            if matches!(row.kind, Kind::Toggle | Kind::Check) {
                assert_eq!(row.initial.0 == "开启", on.contains(&row.key), "{}", row.key);
            }
        }
    }
    #[test]
    fn complete_pinned_settings_surface_with_unique_keys() {
        let mut keys = std::collections::HashSet::new();
        assert_eq!(GROUPS.len(), 23);
        for group in GROUPS {
            assert!(group.category.is_qml_primary());
            for row in group.rows {
                assert!(keys.insert(row.key), "duplicate key {}", row.key);
                assert!(!row.title.0.is_empty());
            }
        }
        assert_eq!(keys.len(), 110);
        assert!(GROUPS.iter().any(|group| group.rows.windows(3).any(|rows|
            rows[0].key == "lyrics.karaokeEnabled"
                && rows[1].key == "lyrics.glowColor"
                && rows[2].key == "appearance.controlAccentColor"
        )));
        assert!(!keys.contains("window.transparencyEnabled"));
        assert!(!keys.contains("window.askBeforeClosing"));
        assert!(keys.contains("shortcuts.application.volumeUp"));
        assert!(keys.contains("shortcuts.application.volumeDown"));
        assert!(GROUPS.iter().any(|group| group.rows.windows(3).any(|rows|
            rows[0].key == "lyrics.inactiveBlurEnabled"
                && rows[1].key == "lyrics.inactiveBlurStrength"
                && rows[1].kind == Kind::Slider
                && rows[2].key == "lyrics.springScrollingEnabled"
        )));
        for key in [
            "ui.fontFamily",
            "library.analyzeDuplicates",
            "audio.outputDeviceId",
            "background.chooseWallpaper",
            "lyrics.karaokeEnabled",
            "download.lyrics.content.WordTiming",
            "source.manage",
            "account.bilibili.sourceEnabled",
            "shortcuts.global.volumeDown",
            "settings.resetDefaults",
            "playlist.clearSavedLists",
            "about.licenses",
        ] {
            assert!(keys.contains(key), "lost original row {key}");
        }
        assert!(!keys.contains("interface.grid_min_item_width"));
        let rate = GROUPS
            .iter()
            .flat_map(|g| g.rows)
            .find(|r| r.key == "ui.refreshRateLimit")
            .unwrap();
        assert_eq!(
            rate.options.iter().map(|o| o.value).collect::<Vec<_>>(),
            ["60", "90", "120"]
        );
    }
}
