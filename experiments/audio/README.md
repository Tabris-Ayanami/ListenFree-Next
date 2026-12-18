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
