# 原版音源管理弹窗（#113 / #115）

固定只读设计基准：ListenFree-desktop@09e69cfe03520709aa6b131adbda131516214371，
`music_player_desktop/pages/SettingsPage.qml` 当前音源摘要（960–1033）和 sourceManagerDialog（1375–1668），
`components/AppTheme.qml`、`SettingsCheckBox.qml`、`UiButton.qml` 及 `src/qmlbridge/source_controller.cpp`。
现有设置项、分类和顺序不变，旧工程未修改。

- 正式 GPUI 弹窗：居中 min(w−80,660) × min(h−60,450)、22px 圆角、24px 边距、250px 虚拟列表、74px 行、2px 间距、原选中边框与删除图标、在线/本地导入原序、180ms 缩放、窄窗防溢出。原设置页摘要高度 64px，音源管理胶囊 94×32px，名字按实际选择显示，未选显示「无」。遮罩普通点击不关闭，Esc 与关闭按钮专门处理模态焦点；静止不请求动画帧。
- 上一阶段真实 source_store 选择及 SHA-256/HTTPS origin 审阅、撤销、读取本地文件、两步移除保持不变。点本地导入先打开真实文件选择器和原有路径备用入口，显示文件摘要后必须明确确认，导入仍默认停用。授权、撤销和移除的安全详情在专用宿主确认面板展示选定 digest/来源，不进入 AGY 控件或新增设置项。关闭面板清空待确认输入，返回原列表；未授权不得选中，当前项由持久化结果驱动，界面不乐观假写。事件必须匹配宿主界面代次；真实执行还独立受 source_store 激活代次与授权校验约束。
- 「允许更新弹窗」保持原版默认选中（source_controller 原值 true），但尚无更新检查后端，控件明确不可用，未伪造更新生效或写入假设置；在线导入原位禁用；Windows SourceHost 存在且有效授权/单项选择时仅开放原重新连接初始化入口，Linux 不执行任意脚本。选中不代表真实播放已接通。
- 当前表面是不透明 QML token 兜底，深色选中复选框保留原版白色对浅 accent 的原值；后续实际共享 GPU 材质方可评价液态玻璃。Windows MSVC、LPAC/Job/真实音频、物理 GPU、165Hz 均需真实本机验收，不由 Linux/交叉链接代替。
