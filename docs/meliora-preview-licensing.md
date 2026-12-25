# Meliora 本地 Windows 预览 · 依赖许可清点

范围：固定 Meliora `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`，GPUI CE `ae7c41157feb180ce096cd1afdb2d6b48850b539`，`Cargo.lock` SHA-256 `5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2`，本地预览 `--no-default-features`。记录于 2026-12-22。**这是初始清点，不是完整发行物 SBOM、法律许可确认或发布授权。**

## 实际生成的清单

在 Debian 13 x64 / Rust 1.100.1 的隔离 checkout 运行：

```sh
cargo tree --locked --offline --target x86_64-pc-windows-gnu \
  --no-default-features -e normal --prefix none --format '{p}|{l}' -p meliora
```

去重（去掉目录路径、`(proc-macro)` 和重复标记），得到 [467 条 package/version/declared license](meliora-windows-dependency-licenses.tsv)，TSV SHA-256 `5e62f8ca1ae064a9cfee49c2857d857cff66f080d89637d617b0381dc995aa1f`。保留 Cargo 原始许可表达式，未把 OR、AND 或旧斜杠写法自行改为另一种许可。该图含编译期 proc-macro、并未覆盖全部 build-script 下载/嵌入资产；不能由它断言所有节点都链接进二进制、或只要元数据声明为 MIT 即可分发。

## 需单独核验的项目

- Meliora 仓储自己的 [LICENSE](https://github.com/li-ming1/meliora/blob/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/LICENSE) 为 Apache-2.0；锁定依赖中 MPL-2.0（包括 Symphonia、nucleo）及组合许可不能笼统归到顶层 Apache。需分别收集实际源/NOTICE、修改记录和许可文本。
- `gpui-unofficial 0.231.2` 的 Cargo 声明空值；上游 [本地 shim 清单](https://github.com/li-ming1/meliora/blob/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/vendor/gpui-unofficial-shim/Cargo.toml) 的注释把此代码归因于 mailliw 的 Apache-2.0 项目 `74c47fc`。该说明不是许可证文本；分发前核对其原始来源并收录。锁定 GPUI CE 本身则需检查对应 revision 各 crate 及第三方资源。
- `fdk-aac-sys 0.5.0` 容易漏项：Cargo 声明 MIT（Rust FFI），但实际源码包下 `aac/NOTICE` 的 SHA-256 为 `95ec80da40b4af12ad4c4f3158c9cfb80f2479f3246e4260cb600827cc8c7836`，为另一份 Fraunhofer FDK AAC 许可。该文本包含原始/修改源提供、完整许可和修改版标识/日期要求，也明确软件许可不授予专利许可。当前 GNU 交叉构建用的临时 SHORT 重载修正是修改，虽然构建后缓存已恢复，也不能把生成的 EXE 当作不带修改的 FDK。暂不能声称外发门已过；不给用户自动购买许可，不通过关掉 AAC 或降低解码能力来解决。优先检查成熟的 Windows 系统解码路径或完整归档义务的可行性，再按真实格式覆盖测试决定。
- [Tabler 图标和 Meliora 自制图标](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4/assets/icons) 目录确有两份 MIT 许可文件；交付应保留完整文本。不能据此假设应用图标、其他资产均自动同许可。
- 用 FontTools 检查固定源内七个 `assets/fonts/*.ttf` 的实际 name table：5 个 Inter（4.000/git-a52131595）和 Lexend Bold（1.007）声明 SIL OFL 1.1；Roboto Mono Regular（3.000）声明 Apache-2.0。需从对应字体版本收录完整许可、版权和保留字名要求（不拿其他版本的网页标记代替实际文件声明）。禁止使用 Apple 商业字体/图标/截图资产。

## 外发前门槛（待完成）

1. 对最终实际 feature/target 重新冻结依赖图；补全 build 依赖、子模块/静态库、嵌入图标/字体/资源的来源和文本，核查全部 vendored 及含修改的许可。
2. 将最终构建的精确源与必要的第三方源、修改通知和完整许可伴随包保存；确认 AAC 软件与专利条件或经验证的替代后端能力，未满足不能说已正式可分发。
3. Windows 实机启动、试播、隔离性和界面是独立验收项。不改变仓库可见性、权限、workflow，不创建 Release/Tag、不上传个人歌曲/脚本或凭据，不使用付费额度。已生成的交叉编译文件仅用于云端开发核验，不据此宣称可以交付 Windows 产品。

## 2026-12-22：实际许可文本收集与缺项追溯

新增 `python3 scripts/collect-meliora-notices.py PREPARED_SOURCE NEW_DIRECTORY`（Rust 1.100.1、已缓存锁定依赖、Python 3）。固定上游与锁文件 SHA 检验，运行 `cargo metadata --offline --locked --no-default-features --filter-platform`；分别遍历 Windows x64 GNU 与 Linux host 的 normal/build 边，不遍历 dev-only 边。取两图保守并集，**不能解读为最终静态链接的所有/仅有依赖**。脚本收集实际已存在的许可/NOTICE/COPYING 等文本，包括 root/ancestor 的继承候选、FDK 的内嵌 AAC NOTICE 与两个图标许可；不会读取用户个人资料或覆盖既有目录。

- Windows 图 533 项、Linux 图 663 项，保守并集 712 项；原包实际发现 1,182 份文本文件（含继承及重复），41 项找不到对应文本，其中 Windows 图 28 项，1 项缺 Cargo 声明（gpui-unofficial shim）。Manifest + 完整文件目录双次生成逐字节一致；既存目录拒绝覆盖。Manifest SHA-256 `6504ffb2fb22f7f9e39601306380c4c49390cf6eaa2e53d5d13b721d0ad8b91e`。这不是此前 467 个 normal-only 声明条目的替代统计。
- 对 Windows 28 个原包缺项，根据各包 `.cargo_vcs_info.json` 与仓库元数据（Contemporary i18n 的 README 指向其源码仓库），从其**精确公开 Git commit** 实际提取了 25 个包所对应的 29 份独立许可文本（132,789 字节，逐份 SHA-256/字节数核对）。[恢复清单](meliora-notice-recovery.json) 保存每个包、版本、repo、commit 与文件指纹。清单 SHA-256 `060cfd4a195da36ef7315f39ba853ee23e3f9ee6d51e3171cfa8f60ac5e7bc50`。以后可按固定出处重新取文件并验证，不依赖当前缓存。
- 尚有三个 Windows 原包缺项：realfft 3.5.0 与 seahash 4.1.0 在精确提交中也无完整独立 NOTICE/许可文本（Cargo 声明 MIT，不能编造 copyright；realfft README 亦声明 MIT）；winapi-x86_64-pc-windows-gnu 0.4.0 无确切 VCS SHA，但源码头声明 2016 winapi-rs 开发者版权与 Apache/MIT；同一项目 winapi 0.3.9 包携两份许可，仍需核对可用性及导入库来源。FDK 的 C 许可证已收集，但 Rust wrapper MIT 声明与 AAC 软件/专利/源码交付条件仍要单独核对，不能以一个 NOTICE 推断全部完成。
- 继续补齐字体实际版本的许可、GPUI shim、其他资源与 Windows 专属构建/发布范围；禁止把自动搜集器的“发现文本”视为许可审核放行。当前 Windows 二进制仍限云端开发核验，未分发、不新增购买。

### 内嵌字体的实际历史追溯

已从 Meliora 首次导入的精确 commit [0a5373b](https://github.com/li-ming1/meliora/tree/0a5373b2171472eb1c4be4bd1269d1b0a8b6511c/assets/fonts) 提取七份原 TTF，核对固定当前源码中的实际字体。上游 [e15da5d](https://github.com/li-ming1/meliora/commit/e15da5d868552ef449a0254c09a6a80f0ac277c6) 以字体子集方式减小文件，派生脚本在固定源 `tools/subset_bundled_fonts.py`（SHA-256 `9bc2f87ed74b0fa4807df840ed22d98a37661c43c37d58bde0bfd6a65d1136e3`）。故不能拿当前文件与原版全字体二进制不同视为错误，亦不能把上游体积目标当成 ListenFree 的实测性能。

- **Inter 4.0**：[官方 v4.0 发布包](https://github.com/rsms/inter/releases/tag/v4.0)，ZIP SHA-256 `ff970a5d4561a04f102a7cb781adbd6ac4e9b6c460914c7a101f15acb7f7d1a4`；五个未子集化 Meliora 原文件与官方 `extras/ttf/` 全部字节相同，许可 `LICENSE.txt` SHA-256 `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` 实际提取。后续保留完整文本、原始版权、注明子集化和核查保留名称条款。
- **Lexend 1.007**：官方 [6b228315](https://github.com/googlefonts/lexend/tree/6b228315aaa312f4631fdeac5da7a26135f68078) 版本日期一致；其静态 TTF 有 ttfautohint、850 字形，Meliora 未子集化版 845 字形，无 hinting 版本后缀，**并非字节相同**。实际提取该历史提交的 OFL.txt，SHA-256 `5da8505887d0fa7fe963445fd58852707fda34adfeb65af25c99d152bab285bd`；字体内版权/版本及 OFL1.1 声明一致，仍要保留差异来源说明。
- **Roboto Mono 3.000**：实际字体铭文及 [Google Fonts 2020 v3.000 版本](https://github.com/google/fonts/commit/4df0b673c9b316ad5e8de8fa70b0768ab66c87d6) 对应 Apache-2.0；官方静态文件不与 Meliora 原字体逐字节相同，历史完整 `apache/robotomono/LICENSE.txt` SHA-256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30` 已提取。不要将 [RobotoMono 2025 的 OFL 改许可](https://github.com/googlefonts/RobotoMono/commit/086dca623163602ee5f75b8d8ae5534a1863a40f) 套到旧版字体上。

| 字体 | 原字形数 | 当前字形数 | 原始 SHA-256（Meliora 0a5373） | 当前 SHA-256 |
|---|---:|---:|---|---|
| Inter-Bold.ttf | 2926 | 1040 | `0cb1bc1335372d9e3a0cf6f5311c7cce87af90d2a777fdeec18be605a2a70bc1` | `f023643d0d53dc0fbd15f779da21285025fb1e96a187eba8c835d6e344eae00d` |
| Inter-ExtraBold.ttf | 2926 | 1040 | `3c13487b8f2eba0a78cad4cefd19272b0f4e53d61c223e6b266ddf0b332e9f1c` | `2955dee8ba7ca199700c34877b987fea02f60e5d65fc1894b2e9d59203d26a87` |
| Inter-Medium.ttf | 2926 | 1040 | `1bda81124d6ae26ed16a7201e2bd93766af5a3b14faf79eea14d191ebbd41146` | `c060572e9b6df553c583052def634efdebef7346b653497d170e597c1a60397b` |
| Inter-Regular.ttf | 2926 | 1040 | `64f8be6e55c37e32ef03da99714bf3aa58b8f2099bfe4f759a7578e3b8291123` | `54ae2622d789d169178c39cdbe28d74e5c490332a07a9c116e4d169b9b74ddef` |
| Inter-SemiBold.ttf | 2926 | 1040 | `0dc98e8aa59585394880f25ab89e6d915ad5134522e961b046ca51fad3a18255` | `b4be2d4e6fbcfafb473b3c6958ec3dc544a6ca00873f32bc20ddc73ce6f33c65` |
| Lexend-Bold.ttf | 845 | 535 | `7770405802303463dba20d8163b9117ade2a1f960fd9ce7a7ec5b480a449d449` | `f08d804061085a54e817d31f2cf310f9cb72eb8ddedd5f5216510cf2ee5864eb` |
| RobotoMono-Regular.ttf | 999 | 524 | `8d9a1fa4dfe5a5deea780f6513996141425ef782d7cc5665d4d459146fd3a71c` | `6eb0cc099ca9bbb52be5cad1ae3943a4870dfcc9b3393555919dae6ed429cf31` |

本轮没有替换或继续子集化字体，没有降低现有功能或画质；真实字体许可随发行物保存与完整分发放行仍须完成。


## 2026-12-22：可复核的 FDK 源码伴随包（仍未放行分发）

新增 `python3 scripts/prepare-fdk-source-companion.py LOCKED_FDK_CRATE NEW_DIRECTORY`。仅接受 Cargo.lock 精确 `fdk-aac-sys 0.5.0` 原始 crate（SHA-256 `24516d2611506d5cb1833555adc75f6baf9fe2706b9c13e6fc33a6b22c51ca83`），核对原头文件和完整 AAC NOTICE，不读取项目其他文件或用户资料。输出原始 crate、完整修改后源码 tar.gz、原 NOTICE 及显著第三方修改版本标识/日期、变更说明和文件指纹；源码内亦含修改标识。与 Windows GNU 构建脚本使用完全相同的两条重复 SHORT 重载删除，不改变解码算法或支持格式。

实际 Debian 13 / Python 3：从锁定 crate 生成两次，输出目录逐文件相同，归档 SHA-256 `32b473179702e1618d7fd98d6dc01daa2f79399456eff5976ab89bdb8e012a8f`；原始 423 文件有 422 个逐字节相同，只有 `aac/libFDK/include/common_fix.h` 修改为 SHA-256 `456aa9066d277ecf39eaf97cce6bba6ea6c845a1bed2081adfa7802738d8ca24`，添加一份显著修改声明，原完整 NOTICE SHA 不变。冲突目录拒绝覆盖、坏 crate 拒绝且不产生输出。仅脚本及记录纳入私库，源码归档留在开发环境，未上传或发布。

该伴随包减少源码交付准备缺口，但不代表 FDK 专利条件、Rust FFI MIT 许可文本或最终发行物其他依赖/素材已确认；不得据此分发 Windows PE。无付费、无禁用 AAC、无修改其他依赖。后续实际构建时将 PE、精确源指纹、伴随包和完整依赖声明绑定，再逐项完成许可门与实机验收。

### 2018 WinAPI 导入库来源复核（2026-12-22）

此前 28 个 Windows 缺项中的 `winapi-x86_64-pc-windows-gnu 0.4.0` 已找到与实际包内容完全对应的上游提交：[9497609](https://github.com/retep998/winapi-rs/commit/9497609ef44cc9bcd16cd2411c0ee6ccaf5483aa)（2018-02-05）。实际对锁定 crate 的 **1416 个 .a 导入库 + Cargo.toml.orig、src/lib.rs、build.rs 共 1419 个文件**计算 Git blob ID，全部与该提交 `x86_64/` 对应条目一致；原包无 VCS 声明，但此为精确内容匹配，不靠猜版本号。后续 [fa4e2c5](https://github.com/retep998/winapi-rs/commit/fa4e2c5a6dc495c71e6031bdde2e52870ebf6fdf) 专门为导入库 crate 增加两份许可证并更新 MIT 版权年份，1416 个库和 Rust 源仍完全一致，仅 manifest 改 include 列表。

采用实际匹配提交的根 `LICENSE-MIT`（1,068 字节，SHA-256 `5b19674a1db628a475850a131956ed49521b744e3dda8f5a94141f9aba681219`）与 `LICENSE-APACHE`（11,357 字节，SHA-256 `b40930bbcf80744c86c46a12bc9da056641d722716c378f5659b9e555ef833e1`）作可核对出处。恢复清单更新后 SHA-256 `f4a7b026538e380b2fe8a26e0cb276f9209a156933f902816558d6f864dccf61`。历史缺项中现在 26/28 有已核对上游内容的文本恢复记录；仍余 realfft 与 seahash 的完整独立 MIT 文本缺项，其他许可证、FDK 专利及最终发行门不变。

2026-12-25：正式 `online_sources` Windows GNU normal/build 锁定依赖图的声明表补齐至 529 个实际可达包（含账号协议既有 AES/CBC/MD5/BigUint/Zeroize 依赖及此前在线图遗漏）。[账号加密依赖原始许可证](third-party/account-crypto/README.md) 保留所选锁定 crates 的精确文本。声明表和私有开发归属不是完整公开分发许可，仍保留上文各分发闸门。
