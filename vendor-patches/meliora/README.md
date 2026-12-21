# Meliora 底座候选：本地预览隔离补丁

上游 [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4)，固定提交 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`。此补丁修改四个源码文件而非引入整份上游工程。保留[上游 Apache-2.0 许可](LICENSE-APACHE.txt)。这不是最终底座决定，不是产品发布包，也不包含上游字体等资产。

- 首启或配置缺项时不自动索引 Windows 音乐库；文件监视默认关闭。明确选择的目录和监视偏好仍可使用。
- 采用预览专用数据/日志根、重启交接名、Windows 互斥量及托盘激活窗口类。启动路径不调用上游旧目录迁移。
- 本补丁只用于本地播放原型；编译时阻止打开上游在线特性和更新器。本项目后续的授权音源验收不变。

从仓库根目录用 Bash（Windows 可用 Git Bash）将源码准备到一个**不存在**的独立目录。脚本只获取固定上游 commit、检验并应用隔离补丁；不会覆盖现有目录、读取个人 `.env`、构建或启动程序。后续构建也不要复制旧 `.env`，上游 `build.rs` 会读取它并向编译环境传变量。

```sh
bash scripts/prepare-meliora-preview.sh ../meliora-local-preview
cd ../meliora-local-preview
```

Windows x64 构建在 Visual Studio C++ 工具链、Windows SDK、CMake 和 Rust MSVC 目标就绪后运行。只做本地预览，不开启 `kugou`、`online` 或 `online_sources`：

```powershell
cargo test --locked --no-default-features -p meliora-settings -p meliora-core
cargo build --locked --release --no-default-features --target x86_64-pc-windows-msvc
```

**源码准备已实测**：Debian 13 上从官方仓库获取精确提交，在含空格的新目录重放补丁，与前一工作副本的四文件 diff 一致；既存目录的哨兵文件未被覆盖。Windows Git Bash 尚未实测。

**此前测试**：重放补丁并逐字节比较四个修改文件；Debian/Rust 1.100.1 下，将修改后的实际 `scan.rs` 与 `paths.rs` 放入最小测试 crate，用上游锁文件版本（含 serde/camino/directories）复跑离线 Release **6/6**，覆盖缺省扫描、显式路径、隔离标识和日志路径。这些是模块测试，不是上述 Windows MSVC 构建或 Windows 进程；互斥量、托盘、迁移哨兵、无网络首启和实机音频仍待验证。

依赖观察：上游锁定的 `serde 1.0.229` 可按锁文件取包并通过上述测试，但 Cargo 拒绝新解析这个已撤回版本。[Serde 维护者说明](https://github.com/serde-rs/serde/issues/3088#issuecomment-7533912106) 指向较旧工具链的 Cargo 版本回退解析问题。不要为此手改锁文件；应独立更新并测试新锁，再考虑分发。AAC 与第三方素材许可仍需核对；从固定上游七个 TTF 的内嵌元数据已核对 Inter 和 Lexend 标注 OFL 1.1，Roboto Mono 标注 Apache-2.0，这不是完整的字体分发核验。继续按 [Windows 试播与首启验收](../../docs/rust-gpui-smoke.md) 执行。
