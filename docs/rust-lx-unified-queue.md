# 洛雪授权音源：本地 / 在线统一播放队列

对应 #16、#66。基准：ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371 的 `SettingsPage.qml`（歌曲播放行为与在线播放音质）、`SongTable.qml` 138–162、205–261、`SongRow.qml` 73–119、`source_controller.cpp` 823–884 与 `platform_catalog.cpp`。不新增或删除原设定项，不改变播放浮岛、曲目表控件顺序。依赖正式的 #117 目录身份 / SourceHost 请求验证，不使用真实用户脚本、凭据或音乐测试。

- `AuthorizedLxTrack` 依据歌曲平台 / 数字 ID / 确切音源授权激活代次生成保留的 `listenfree.invalid/lx-v1` 哈希队列标识，不是可访问 URL。序列化、曲目事件、队列匹配均保留此标识，拒绝无对应身份的持久化标识；不写入临时签名媒体 URL。不同代次不可互相代替，音质切换不改变队列身份。
- 起播与下一首实际预开均调用原生产 SourceHost（Windows LPAC/Job），匹配确切授权及同一子进程声明，解析后的 URL 与受限 MediaAccess 必须一同持有。保留标识和已打开 transport 的区分；只允许同标识、同授权的预开流挂接，再检查实际 URL 和授权，不写回媒体 URL，不共用磁盘缓存，不调用裸 URL 下载。Linux 仍禁止生产任意 JS。
- SourceHost 解析与准备线程有既有超时／失效处理。队列导航取消未完成预备，迟到流不挂接。授权明确改变时通知播放线程，包括暂停时；只丢弃受影响的 online 准备，当前授权失效时先关闭物理输出、停止/清空缓冲，之后本地曲目仍可打开。播放中每秒检查当前源授权；再次播放/定位/挂接前检查。已有阻塞 I/O 的物理取消延迟、Windows 设备清空和音频间隙需实机测量，不能宣称即时零样本或零间隔。
- 搜索歌曲/在线集合曲目原行的单击播放图标、双击、右键立即播放/下一首/入队，以及悬停下一首，可连接已明确授权并在本次会话成功“重新连接”的酷我 / 网易云平台；没有声明 musicUrl 和已识别音质、授权代次失效、Linux、未验证初始化时保持不可用，不发媒体请求。点击时重新验证，播放核心再次独立验证。重启不自动初始化源预览；非自动播放的恢复队列不联网。显式重连不代表实际在线音乐已通过验收。
- 原版 `playback.quality` 仍为 FLAC（默认）、320k、128k 三档，Windows 在线源构建真实保存并应用到下次解析；源不支持时按原声明回退。更改音质丢弃旧在线预开，不重开当前正在播的媒体。Linux 生产 JS 禁用时设置行仍保持原位。设置备份只保存这三个非敏感原始档位。
- 发现页曲目动作、在线歌词/封面专用处理、真实第三方服务兼容、B 站、账户登录、在线下载、真实 Windows MSVC/LPAC/WASAPI/165Hz 与功耗尚需后续验收；未添加新的产品菜单或账号功能。

## 自测

锁定版本构建；测试只用合成身份、独立临时原点、非音乐诊断 PCM WAV 与显式开发测试 feature。默认产品编译不含回环 fixture。单独验证授权代次、标识不可访问、序列化丢弃签名 URL、实际预开/挂接、定位、取消、与本地文件切换。

本轮 Linux Debian 13 / Rust 1.100.1：
- 正式应用 `cargo build --offline --locked --no-default-features --features online_sources --bin meliora -j1` 全量链接，产物在 Xvfb 软件渲染实际启动。独立空便携配置首启 0 首；设置独立诊断目录后扫描 3 首 WAV，实际歌曲表双击、浮岛/队列显示及真实解码与预开挂接通过。ALSA null 端点不按物理时钟定速，记录有 underrun，**不得用它评价音频输出、切歌延迟或性能**。
- `LISTENFREE_TEST_SOURCEHOST=<独立编译的真实 SourceHost 可执行文件> cargo test --offline --locked --no-default-features --features online_sources,meliora-playback/listenfree_source_smoke -p meliora -p meliora-core -p meliora-playback -p meliora-settings --bin meliora --lib -j1`：应用 440、Core 197、Playback 177、Settings 47 通过，0 失败（分别 7、5、2、0 忽略）。测试 feature 的独立回环 HTTP Range 实际解码非音乐诊断 WAV、预开/挂接保持标识、定位、取消、拒绝 legacy 钩子、回到本地流；此测试不执行任意个人 JS、不访问真实音乐服务、不替代 Windows LPAC/真实声卡验收。
