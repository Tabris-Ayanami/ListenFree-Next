# Rust / GPUI 第一阶段 · 候选与放行条件

冻结的 C++ 基线：`5be175f3f1f8c796564a74c13b8b0777de0b572a`。只复用已验证的产品行为、回归夹具与测量口径。

| 参考 | 核验的源码提交 | 初步结论 |
|---|---|---|
| [Meliora](https://github.com/li-ming1/meliora) | `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`（v0.0.9 tag） | 首选。顶层 Apache-2.0；GPUI CE + shim，依赖有 CPAL、Symphonia 0.6、Opus/AAC 原生构建、SQLx/SQLite。源码有独立 core/playback/library crates、队列、解码与输出、SMTC/托盘、歌词。crate 边界不等于完全去 GPUI；播放/核心对 GPUI 的类型依赖需清点。 |
| [Apple Music Demo](https://github.com/cradiy/gpui-apple-music-demo) | `2f725099259115becf93afaed816239737f0f045` | MIT 项目声明；其 Cargo 实际锁 Fusion `d6c84124`，并非 Meliora 的 GPUI CE。只参考效果调用、绘制层和歌词技术；不用其布局。 |
| [GPUI Fusion](https://github.com/cradiy/gpui-fusion) | `343388927459765a6b91b33f4e01b792150aaf18`（另需检查 Demo 所钉版本） | Apache-2.0/MIT 按包分列，Liquid Glass Studio 另带 MIT 声明；渲染后端和效果在当前 Meliora 上是否可复用尚未证明。 |
| [NetEase-Music-GPUI](https://github.com/AMagicPear/netease-music-gpui) | `c1ac0938d3889d29c3da200d07c65aff2b54ccdf` | GPUI Fast + 补丁，README 说明该分支 Windows 尚需验证。未确认仓库级许可前只作接口与测试参考，不导入源码或资产。 |
| [RustMusic](https://github.com/LingyunStudio/RustMusic) | `94627ec362cae1f1912e72ccf9a597fad02f9da4` | Apache-2.0 项目声明；Rust + Tauri/React，不作为 GPUI UI 底座。参考独占输出、桌面歌词和合法流式播放的测试能力；不自动引入其线上客户端实现。 |

## 证据和待测项

- **上游 Windows 构建证据**：[v0.0.9 MSVC x64](https://github.com/li-ming1/meliora/actions/runs/46664245954/job/142701723357) 在上述精确 SHA，`cargo build --release --locked --target x86_64-pc-windows-msvc --features kugou` 编译并打包成功。这不是我们的重编，也不是 Windows 音频或视觉实测。默认特性和在线特性构建分别核验。
- **源码核验不是听音测试**：本地文件、SMTC/托盘和 SQLite 有实现；预加载、连续同格式边界、HTTP 首包/Range/断流、seek、设备变化和后台分进程效果需用合成输入逐条测。仅默认关闭某特性不代表放弃需求。
- **依赖放行**：固定 Cargo.lock；核对 CPAL/GPUI 的平台依赖、AAC/Opus 的原生链接与许可证、字体/图标及更新器。派生版不应从 Meliora 更新源自动更新。保留上游许可证、修改声明及第三方归属；未核准资产不打包。
- **Windows 预览放行**：本地合成 WAV/FLAC/MP3 打开、出声、进度、拖动、暂停、连续切歌；1 万曲目曲库滚动；自制 LRC 跟随与点击定位；浮岛完成 ListenFree 框架和次序，采集真实截图及构建标识。165 Hz、帧时间、低功耗、正确的音频连续性等仍按 [原验收口径](validation.md) 实测。
- **取舍**：先保留一套 Meliora 的 GPUI CE 进行底座复现。独立核验 Fusion 样本后，才比较移植所需最小效果能力和替换整套 GPUI 的维护/性能代价。不以演示帧率或上游 README 宣称选型成功。