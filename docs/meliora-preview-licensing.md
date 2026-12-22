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
