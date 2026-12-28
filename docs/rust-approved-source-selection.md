# 原版单一音源选择与 SourceHost 正式入口（#16）
只读原版 ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371 的 SettingsPage.qml（currentSourceId、selectSource、音源选择/管理、单一当前项及重新连接）是设计基准。没有新增或删除设置项。

- **原版交互（2026-12-28 负责人确认选项 1）**：在原有音源管理弹窗中本地导入 `.js`/`.mjs` 或在线导入公网 HTTPS 脚本后，直接保存、选中并自动在 Windows LPAC SourceHost 中初始化连接，不再要求用户手动填写精确域名白名单或经过二次安全弹窗；点击任意音源行直接切换并重新连接，删除当前音源时自动回退至首个剩余音源或清空选择；Windows 启动时在后台自动初始化上次选中的音源。切换、重选、清空或移除仍立即使旧激活代次（`SourceSelection`）失效。Linux 仍仅允许管理列表，禁止未隔离执行任意 JS。
- **底层无感安全隔离**：真正的运行入口 `Session::run_approved` 与 `probe_approved` 仅允许 Windows 使用同目录固定普通 `listenfree-sourcehost.exe`，经由 LPAC + Job Object 沙箱与 `hello` 隔离标识校验运行；网络传输层对所有请求与公网重定向（最多 5 跳）执行 DNS-pinned 公网 IP 校验，硬拦截本机/内网/保留网段 SSRF 与危险传输头，且绝不向第三方脚本暴露本地文件或网易云/B站账号凭据。
- Windows x64 私有开发构建脚本在应用之前从独立锁构建 SourceHost，验证两者 AMD64 PE，同目录打包，记录双 SHA256 和 SourceHost 第三方声明；可选 RunTests 使用子进程明确测试入口并还原环境。仍须 Windows MSVC / LPAC / Job/WASAPI 本机实测，当前不发布正式版本。
- 后续将已选合法源 token、歌曲结构化身份、真实授权链和统一播放队列相接；不能直接把元数据中的任意链接当播放地址、把签名媒体 URL 或私人脚本/凭据持久化或写日志。
- 原 UI 材质仍为确定性的本地 GPUI 组件（真实共享 GPU 液态玻璃待完善），未宣称 Windows 硬件性能或 165Hz 实测。所有测试使用合成无音频脚本或公开曲目元数据；不接触私人音源/歌曲，未请求任何受保护音频或歌词。

## Windows 独立验证（无需真实歌曲）
1. 使用 `scripts/build-listenfree-windows.ps1` 在 Windows x64 Developer PowerShell 生成全新私有便携目录，核对两份 EXE 和 BUILD.txt。不要复制私人音源、账号或曲库到仓库。
2. 在独立测试目录创建 UTF-8 `synthetic-probe.js`：
   ```js
   /** @name Synthetic probe (no media) */
   lx.on('request', () => { throw new Error('No track request in this fixture'); });
   lx.send('inited', { sources: { kw: { name: 'Synthetic', type: 'music', actions: ['musicUrl'], qualitys: ['flac'] } } });
   ```
   仅其声明初始化可成功；它不提供歌曲，不请求互联网，不会播放。
3. 打开便携程序原版音源管理，点击「本地导入」选择 `synthetic-probe.js`，导入后会自动切换并初始化连接，显示声明平台 `kw`；重启程序会自动在后台重连该音源。切换另一合成来源或移除必须使旧代次失效。
4. 仍需独立运行 SourceHost README 的 Windows LPAC/Job/file/network/child 禁止测试和应用本机验收，不因声明初始化成功就视为真实点播、歌词、下载或 Windows 声卡性能成功。
