# 原版设置：登录启动、关闭时询问

对应 #66，只实现已经存在的两个原版设置（不增加分类、控件或用户配置项）。

- 原版 SettingsPage.qml L578 登录时启动；src/app/platform_settings.cpp L240–255 使用当前用户 Run 注册表项。新版本只操作独立值名 ListenFreeNext（保留旧项目 ListenFree），仅由原设置行的用户点击触发。读取实际注册情况、再次核对后写入或删除、读回核验。引用 [Microsoft Run/RunOnce 文档](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)。使用当前运行的 exe 路径、引号及 UTF-16，无任何命令行参数或 shell；仅匹配自己的注册值，其他安装路径/非预期值不自动覆盖或删除。错误/不支持时明确不可用。没有管理员权限、计划任务、RunOnce、StartupApproved 或自动重注册；不随启动、配置导入、备份、恢复默认值写入 OS。Windows 系统启动策略仍可能阻止注册程序实际启动。
- 原版 SettingsPage.qml L1191 默认开启关闭时询问；platform_settings.cpp L320–341 优先托盘隐藏，否则 native QMessageBox 问题（退出 ListenFree / 确定退出播放器？、是/否，安全默认否），原版显式托盘退出直接退出。正式 GPUI 共享主窗口 ✕、系统关闭、Ctrl+W 路径；仅真正退出才询问，托盘隐藏不询问，取消/关闭/错误不改变当前播放状态，重复关闭不会弹多个框。独立设置窗关闭不影响主窗。使用现有平台原生 prompt（Linux 用 GPUI 自带平台回退），仅肯定答案退出；没有另造 QML UI。默认开启、配置和原版备份键持久化，用户关闭开关后直接退出。
- 实机验收仍由 Windows 本机执行：首次打开设置确认实际注册状态；仅手动点击开启/关闭，检查当前用户 Run 的 ListenFreeNext 值；注意 Windows 启动应用系统策略。主窗关闭选择否应继续当前播放，选择是退出，关闭开关后直接退出。已有托盘隐藏行为及明确退出入口不变。云端不能验证实际 Windows 登录、TaskDialog、设备或音频输出。
