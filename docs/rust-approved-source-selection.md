# 原版单一音源选择与 SourceHost 正式入口（#16）
只读原版 ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371 的 SettingsPage.qml（currentSourceId、selectSource、音源选择/管理、单一当前项及重新连接）是设计基准。没有新增或删除设置项。

- 在原有音源管理流程中导入本地 JS 必须仍先审阅文件摘要、SHA-256 与明确 HTTPS origins；保存权限不自动启用或执行脚本。用户单独选择一项已批准来源，当前项真实保存为独立私有 profile JSON，设置页原有当前音源行也显示此项。切换、撤销和重新授权使旧选择代次失效；重新选择同一项也产生新的代次。无有效授权不允许选择。损坏的选择记录保留、不自动覆写；仍可审阅、撤销、移除其他来源。Linux 可管理和保存选择，但明确禁止运行未隔离的任意 JS。
- 真正的运行入口 `Session::run_approved` 和原版「重新连接」初始化探针 `probe_approved` 仅允许 Windows 使用应用包同目录的固定普通 SourceHost.exe，经过现有 LPAC/Job 启动器以及 hello 隔离标识检查。无 Linux 执行回退，不能自选子进程路径。绑定 `SourceSelection`（digest+独立激活代次）与 `ApprovedSource`（真实字节+origin grant 代次），网络传输、返回和关闭各信任边界再次核查；旧 token 绝不因同一 digest 重选而恢复权限。重新连接只初始化源并显示固定的声明平台、已知动作和质量（不代表服务、链接或播放可用），不提交歌曲播放请求。未经用户批准不自动探测脚本或网络。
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
3. 打开便携程序原版音源管理，导入/核对 SHA-256，明确批准 `https://example.com`（合成脚本不请求它），单独点击选择；重启核对选择保持。点击重新连接仅应显示 kw 声明，不应发出歌曲请求。撤销、切换另一合成来源或重选必须使旧代次失效。
4. 仍需独立运行 SourceHost README 的 Windows LPAC/Job/file/network/child 禁止测试和应用本机验收，不因声明初始化成功就视为真实点播、歌词、下载或 Windows 声卡性能成功。
