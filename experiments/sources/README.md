# 洛雪桌面端自定义音源接口离线实验

以[洛雪桌面端自定义源编写说明](https://lxmusic.toside.cn/desktop/custom-source)为参照，运行 `node --test experiments/sources/check_lx_contract.mjs`。仅调用随测试编写的可信合成回调，通知和 HTTP 都由本地替身完成。没有脚本导入入口，不接受第三方脚本，不访问音源域名或音乐文件。不能把本模块当作可隔离外部代码的安全宿主。

覆盖 `inited`、能力申报、异步 `request` 和回调响应体；五个平台键与四种音质的 20 种组合传入原样合成 ID / 嵌套字段。测试本地 `null` 音质、歌词、封面、Buffer、参数和 HTTP 拒绝、请求取消、双级超时、回调异常与并发隔离。测试不改写返回 URL，不自动降低音质。样本使用保留的 `.invalid` 域名，不发送网络请求。各平台的真实字段、真实音源的兼容性、宿主工具 API 全集、账号隔离与生产播放一概未验证。[本次测试输出](evidence/lx-contract.tap)。
