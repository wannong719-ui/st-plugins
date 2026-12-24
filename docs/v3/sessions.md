# 帧流会话草案（未启用）

当前 ST 实现见[屏幕选区交互会话](interactive.md)。此处保留早期设计供参考。

[开发指南](README.md) · [消息布局](protocol.md) · [错误处理](errors.md)

**仅供官方验证的扩展草案。** 普通第三方插件实现 once 即可。首版仅约定两个组合。frames → image 用于滚动拼接，frames → file 用于 GIF 或 MP4 录制。ST 提供框选、采集、录制指示、停止、取消和保存，由插件拼接或编码。

## 一次操作一个进程

沿用 --st-v3 和[消息布局](protocol.md)，双方保持输入和输出管道开启。每条控制消息都有 type 和 bytes。无正文时 bytes 为 0。一次连接只服务一个会话，不复用进程。首版同时只允许一个持续采集任务。与采集无冲突的文字任务可独立执行。

| 当前状态 | ST 发出 | 插件响应 | 下一状态 |
|---|---|---|---|
| 启动中 | start | ready | 运行中 |
| 运行中 | frame | ack，回显 seq | 运行中 |
| 运行中，仅录制 | pause | paused | 暂停中 |
| 暂停中 | resume | resumed | 运行中 |
| 运行或暂停中 | stop | 零或多条 progress，再返回最终 image 或 file | 已结束 |
| 任意未结束状态 | cancel | cancelled | 已取消 |
| 任意未结束状态 | 发生错误 | error | 已失败 |

start 包含 width、height（正整数像素）、format（长截图为 png，录制为 gif 或 mp4）和 settings。录制另带 fps，范围 1 至 60 的整数。插件不能扩大选区或自行开始新一轮采集。除明确列出附加字段的消息外，控制消息只含 type 和 bytes。双方须并发读写管道，不能等到发送完所有帧才开始读取输出。示例为长截图握手。

```json
{"type":"start","width":960,"height":720,"format":"png","settings":{},"bytes":0}
```

```json
{"type":"ready","bytes":0}
```

frame 使用从 1 开始递增的整数 seq，time_us 是排除暂停时间后从会话开始计算的非负微秒数，不能倒退。ST 只发送用户选择的区域。暂停前处理完已经交付的帧。暂停时不采集、不送帧，保留编码状态。停止后禁止追加新帧。收到终态后关闭管道，插件退出。

## 长截图

每次追加发送一张与 start 尺寸相同的 PNG，frame 头带 mime（image/png）、seq、time_us 和实际正文长度。每次确认后再交付下一屏，不能丢帧。ack 的 status 为 appended、unchanged、no_match 或 limit。height 表示当前累计高度。只有 appended 提交新增内容。unchanged 和 no_match 保留上次成果并允许重试。若继续拼接会超过尺寸、解码或传输预算，返回 limit，ST 停止追加并提示保存已有结果。运行中 ST 可据已确认画面显示缩略预览。停止时按单次 image 格式交付最终 PNG。

```json
{"type":"ack","seq":1,"status":"appended","height":720,"bytes":0}
```

## 录制

基础传输使用同一套管道消息，帧正文为自顶向下、逐行紧排的 BGRA8 像素，Alpha 固定为 255。尺寸继承 start，bytes 必须等于宽 × 高 × 4，溢出或超过 64 MiB 时拒绝启动。示例为 960 × 720 的一帧。

```json
{"type":"frame","seq":1,"time_us":0,"pixel_format":"bgra8","bytes":2764800}
```

每帧消费后返回 ack，含 seq 和 bytes（0）。ST 最多允许两帧等待确认。没有空位时丢弃过期采集画面，已发送的帧连续编号，通过时间戳保持时长。ST 收齐确认后发送 pause 或 stop。默认不采集音频。共享内存可在测量吞吐后另行协商，基础协议不要求传递 Windows 句柄。

编码器持续发送 chunk 消息，含从 1 递增的整数 seq 和 1 至 1,048,576 字节正文。chunk 与 frame 独立编号。ST 按序写入本次专用临时文件，使用检查溢出的 64 位计数器累计长度，核对可用空间和本地配额。文件总量不受单次正文上限限制。编码器须支持顺序输出，或在本次临时目录内完成封装后再分块发送。不得把插件提供的路径当成结果。

停止后插件发完剩余 chunk，再发一次无正文的 file 终态。name 服从单次文件名规则，total_bytes 须等于已接收的总字节数且大于零。mime 要与 start.format 一致（image/gif 或 video/mp4）。ST 确认文件格式、长度、EOF 和退出码之后才允许用户另存。此例表示此前已收到 8,192 字节。

```json
{"type":"file","name":"recording.mp4","mime":"video/mp4","total_bytes":8192,"bytes":0}
```

## 退出与恢复

建议握手上限 5 秒，运行期间不设统一的 20 秒总时限。宿主在 5 秒无响应时发送 ping，插件须在 5 秒内回 pong。暂停和等用户滚动也必须响应。停止封装建议限时 30 秒。取消时立即停止传帧，最多等 2 秒，随后回收本次进程树和临时文件。cancelled 与正常完成均退出 0，error 非零。强制取消优先于迟到的完成消息，不保存部分输出。

出现选区失效、显示器布局改变、磁盘不足或身份核验失败时停止采集并提示用户。退出 ST 前允许用户停止并保存或取消。验收须覆盖持续超过 20 秒、暂停恢复、取消与完成竞争、磁盘不足、断连和进程异常。
