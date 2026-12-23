# 本地歌曲信息编辑器（#64）

原版只读参考 `ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371`：`MusicEditorDialog.qml`、`SongContextMenu.qml`、`NowPlayingPage.qml` 与 `PortableSession::readTrackTags/saveTrackTags`。保留原版三栏顺序、封面与基本信息布局、原版 SVG、标签/文件单位和输入交互；实时玻璃材质统一层仍待接入。

产品入口：本地歌曲右键「编辑信息」或 Classic 播放详情原信息按钮。选中实际本地文件后异步读取 Lofty 标签、真实封面与文件属性，保持草稿身份；保存中冻结操作和旧回调，取消不落盘。首批 FLAC/MP3 真实标签保存按同目录临时副本、原文件与歌词指纹、读回核验、未修改标签与图片核对、原文件原子替换与定向重扫；Windows 使用 ReplaceFileW，拒绝非普通本地文件、只读文件和硬链接。已有同名 UTF-8 LRC 同步写入；第二步失败明确报告部分保存，不伪造成功。未知/不可无损保留的标签拒绝保存，保留原始文件；其他格式只读，在线歌曲匹配、歌词匹配、封面替换和其他格式写入仍待接入。播放不因保存主动重启。

合成 FLAC、MP3 真实实际媒体：取消保持原文件哈希，编辑标题/备注/歌词后读回、PCM 解码与嵌入封面原始 SHA-256 一致；旧草稿拒绝覆盖。GPUI 实测菜单、三栏、文字编辑、保存与资料库定向重扫。Windows GNU x64 完整交叉链接是构建证据，未进行 Windows 实机文件占用、ACL、IME/DPI、WASAPI 或硬件验收。
