# Meliora 底座候选：本地预览隔离补丁

上游 [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4)，固定提交 `d536f5d405ef69b8b800bfb32e76700fbb10d9e4`。此补丁修改四个源码文件而非引入整份上游工程。保留[上游 Apache-2.0 许可](LICENSE-APACHE.txt)。这不是最终底座决定，不是产品发布包，也不包含上游字体等资产。

- 首启或配置缺项时不自动索引 Windows 音乐库；文件监视默认关闭。明确选择的目录和监视偏好仍可使用。
- 采用预览专用数据/日志根、重启交接名、Windows 互斥量及托盘激活窗口类。启动路径不调用上游旧目录迁移。
- 本补丁只用于本地播放原型；编译时阻止打开上游在线特性和更新器。本项目后续的授权音源验收不变。

在精确上游提交的干净工作副本中，使用指向本目录补丁的绝对路径：

```sh
git apply --check /path/to/0001-local-preview-isolation.patch
git apply /path/to/0001-local-preview-isolation.patch
cargo test --locked --no-default-features -p meliora-settings -p meliora-core
cargo build --locked --release --no-default-features --target x86_64-pc-windows-msvc
```

**本次真实执行**：重放补丁并逐字节比较四个修改文件；Debian/Rust 1.100.1 下，将修改后的实际 `scan.rs` 与 `paths.rs` 放入最小测试 crate，用上游锁文件版本（含 serde/camino/directories）复跑离线 Release **6/6**，覆盖缺省扫描、显式路径、隔离标识和日志路径。未运行上述完整 workspace 构建或 Windows 进程；互斥量、托盘、迁移哨兵、无网络首启和实机音频仍待验证。

依赖观察：上游锁定的 `serde 1.0.229` 可按锁文件取包并通过上述测试，但 Cargo 拒绝新解析这个已撤回版本。不要为此手改锁文件；分发前应查明原因并测试更新后的锁，另需核对 AAC 与第三方素材许可。继续按 [Windows 试播与首启验收](../../docs/rust-gpui-smoke.md) 执行。
