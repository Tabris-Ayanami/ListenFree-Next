# 阶段 1：PCM 环形缓冲离线验证

这是 C++20 单生产者／单消费者缓冲实验，不是播放器。设备侧入口读取完整交错帧，不加锁、不动态分配；生产端满时返回实际写入，消费端不足时填静音并返回欠载帧数。PCM 不经过 UI 进程。调用者需在生产者和消费者停止后才销毁缓冲；重建、切曲调度、队列和设备管理不在此原型里。

在 Linux 云端从仓库根运行：

```sh
g++ -std=c++20 -O2 -Wall -Wextra -Wpedantic -Werror -pthread \
  experiments/audio/probe.cpp -o /tmp/listenfree-pcm-probe
timeout 20s /tmp/listenfree-pcm-probe
```

不要启用 NDEBUG：探针用断言作为通过门槛。它用同一确定性采样序列切成两段，测试一个回调跨过分轨边界并逐帧与整轨对比，另测双线程顺序、环绕、满缓冲和欠载补零。44.1/48/96 kHz 是软件测试输入，并不代表声卡已在对应速率工作。ASan/UBSan 复测可用 `-O1 -g -fsanitize=address,undefined -fno-omit-frame-pointer -no-pie`；此云环境受限时用 `ASAN_OPTIONS=detect_leaks=0`，不宣称做过泄漏扫描。

未覆盖：有损解码的编码延迟和尾部填充、FFmpeg 与 Qmmp 同条件对照、设备回环、WASAPI、实机开销和功耗。零新增静音仅是已准备的合成 PCM 在软件拼接测试中的结果。

## FFmpeg 实际解码边界（第二轮）

复跑：`python3 experiments/audio/probe_codecs.py artifacts/codec-boundaries.json`。需要 FFmpeg/FFprobe 和 libmp3lame；该工具从合成连续 PCM 切出 18,713 和 22,457 帧，分别编码并实际解码。44.1 和 48 kHz 各重复一套，不打包音频或解码器。用已知原始 PCM 对齐，仅用于实验，不是生产裁切算法。

两种采样率结果一致，见 [实测 JSON](evidence/codec-boundaries.json)：

| 封装 | 两轨拼接多出的帧 | 观察 |
| --- | ---: | --- |
| FLAC | 0 | 与合成整轨逐样本相等 |
| 带 Xing 的 MP3 | 0 | 本次 FFmpeg 已按包附加信息处理首尾，不能重复裁切 |
| 不带 Xing 的 MP3 | 3,758 | 此测试中每轨起始各剩 1,105 帧，尾部分别 918/630 帧 |
| M4A 中的 AAC | 814 | 开头已对齐，但尾部分别多 743/71 帧 |
| ADTS AAC | 2,862 | 此测试中每轨起始各剩 1,024 帧，尾部分别多 743/71 帧 |

对精确写入容器时标的合成 M4A，另用容器给出的精确样本长度实际裁掉尾部，再核对输出是原解码结果的正确前缀，两轨合计恰好 41,170 帧。有损格式不要求与无损逐样本相同，帧数正确也不证明没有听感不连续。真实文件若缺乏可信边界信息，不要根据估算时长或检测静音裁切；可能伤及录音原本的内容。生产型流式适配器、Qmmp 对照、声卡回环和 Windows 性能不在本实验范围内。

## FFmpeg → 定长缓冲 → 离线回调的集成验证

复跑：`python3 experiments/audio/check_splice.py artifacts/ring-splice.json`，依赖上一节工具和 GCC C++20。对 48 kHz 单声道样本实际编码和解码，用 C++ 探针读临时裸 PCM，送入 256 帧缓冲；模拟消费每次读 89 帧，要求有一次回调恰好跨过两首边界。大块输入会触发写入背压，余量必须重送。

FLAC、带 Xing 的 MP3 和正确裁尾的合成 M4A 都输出 41,170 帧，逐字节对比预期解码数据；缺乏可信边界的 MP3/ADTS 保留完整解码输出，不能称为无缝。验证了错误长度、半帧数据、无效参数会报告错误。探针出错前可能已输出部分数据，调用者必须检查退出状态。M4A 只在合成样本已验证容器长度和首部对齐后传入精确长度；实际混杂文件不可套用。探针不接管播放器或声卡，回调只在已知数据就绪时触发，不用“零欠载”推断实际实时性能。[实际运行结果](evidence/ring-splice.json)。
