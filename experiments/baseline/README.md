# 阶段 0：基准输入和汇总工具

这是云端已验证的基准准备件，不是 Windows 采集器或播放器。旧版固定到 [ListenFree v0.3.8](https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371)，实际测量时另外记录发行 EXE 的 SHA-256 和测量条件；源代码提交不能代替发行二进制哈希。

在仓库根目录运行：

```sh
python3 -m unittest discover -s experiments/baseline/tests -v
python3 experiments/baseline/baseline.py make-fixtures artifacts/baseline-fixtures
python3 experiments/baseline/baseline.py summarize \
  --build artifacts/old-1.json artifacts/old-2.json \
  --build artifacts/new-1.json artifacts/new-2.json --out artifacts/summary.json
```

生成 10,000 条合成曲目元数据、120 秒 48 kHz 单声道 16 位 PCM 和 SHA-256 清单。它们是工作负载输入，不代表播放器已支持导入，也不用于主观听感。汇总器为每次试验单独统计最近秩 p50/p95/峰值；至少 100 个有效采样才输出 p99。没有采到的计数不按零填；部分采样明确标出。两组条件不一致时输出差异清单，不计算性能胜负。

## 采样接口

每个 JSON 是单条试验，顶层字段：

- `schema: 1`，`evidence: "synthetic" | "windows"`。
- `build` 和 `exe_sha256` 标记确切二进制。每次试验只能指向一个构建版本。
- `machine`、`display_mode`、`adapter`、`power_mode`、`dpi`、`fixture_sha256`、`scenario`、`audio_endpoint` 用标准化字符串标注；哈希用小写十六进制。其余环境信息可另记，禁止含私人路径、账号或媒体名。
- `samples` 是采样数组，每条至少有 `t_s`，为预热后单调时间，严格递增。可选 `cpu_cores` 是全进程树平均活跃核心数，不是占整机百分比；`private_working_set_bytes` 和 `private_bytes` 分开。不可用省略或填 null。
- “匹配”只表示列出的元数据相同，不是证据真实性声明。真实对照至少交错采样 5 轮、预热 30 秒、每个持续场景至少 60 秒；实际检查进程树范围、采样开销和测量间隔。整机能耗、GPU、真实帧时间和设备回环尚未接入。

## 旧版控件对照起点（静态源码，非实机）

- [浮岛](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/components/FloatingPlayer.qml#L140-L391)：左封面、曲名、艺人／专辑；中上一首、播放／暂停、下一首；右收藏、模式、队列、音量、收起。封面点开详情，播放模式长按切无尽。音量悬停展开、滚轮调节、点击静音。正式对照要记录拖动离开热区、收起后的可用动作与直播分支。
- [主壳](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/AppShell.qml#L836) 包含侧栏与搜索，详情、浮岛、队列独立检查；[播放页](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/pages/NowPlayingPage.qml#L469) 包含歌词交互。正式对照时先测列表滚过玻璃、悬停音量、浮岛展开中途反向、逐字歌词。
- Windows 采集器、打包可执行文件、旧版实测、录屏与对照数据均未交付；这些不应从本工具的离线测试推断。
