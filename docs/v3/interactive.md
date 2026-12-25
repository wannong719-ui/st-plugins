# 屏幕选区交互会话

ST 0.8.0 对本地和官方包开放同一交互会话。[屏幕录制插件](https://github.com/wannong719-ui/st-plugins/tree/main/plugins/recording)和[长截图插件](https://github.com/wannong719-ui/st-plugins/tree/main/plugins/scroll)均可通过「扩展管理」安装。

## 分工与权限

- ST 负责框选、启用状态、设置校验、普通权限启动、进程回收和托盘停止或取消。同一时刻只允许一个插件采集屏幕。收到有效的 `stopped` 后即可截图或启动下一次采集。已有预览各自保留独立的进程、管道和临时文件，全部会话退出后才允许自动重启。用户在截图工具栏、更多菜单或选区快捷键中触发。贴图、历史、本地图片、画布和自动处理均不能启动会话。
- 插件在本机显示控制栏和采集范围，用户确认后再开始采集。用户在选区内按 F8 或点击长截图即确认，编辑时发送 stopped。录制时应持续显示状态并提供停止和取消。GIF 与 MP4 可以共享采集和控制逻辑，按格式选择编码器。长截图可复用[拼接算法](https://github.com/wannong719-ui/st-plugins/blob/main/plugins/common/capture/src/stitch.rs)，GIF 可复用[编码器](https://github.com/wannong719-ui/st-plugins/blob/main/plugins/common/capture/src/gif.rs)。
- 插件自行预览、选择路径及保存。宿主启动录屏（v0.7.0 起）或长截图（v0.7.1 起）时在 `settings.st_appearance` 传入当前解析后的主题（`light` 或 `dark`），该值不写入插件配置。用户主动复制时，插件可将录制文件的临时副本或当前帧写入系统剪贴板，长截图则写入原尺寸图像。取消或断线时停止采集并清理临时数据。宿主不会接收视频帧、读取文件或自动打开路径。权限为能力声明，Windows 普通用户权限仍可访问本机资源和网络，没有沙箱。
- 参考[第三方清单](../../examples/providers/interactive.json)。声明 `mode` 和 `capability` 均为 `interactive`，`region` 输入、`file` 输出、唯一入口 `screenshot`、`network=false` 和按顺序排列的 `screen_capture`、`own_window`、`save_file` 三项权限。设置沿用普通表单，不支持测试连接、动态选项、图片预览或变体。支持自有窗口，禁止后台常驻。
- 完成[本地打包](README.md#本地导入支持范围)后，导入并启用会话扩展。绑定截图内快捷键或从截图工具栏启动，无需占用官方 ID。

## 消息

宿主以 `plugin.exe --st-v3` 启动进程，保持标准输入和输出双向打开。每条消息以 4 字节小端无符号数给出后续 UTF-8 JSON 的字节数，`bytes` 恒为 0，无正文。每次写完立即刷新，标准输出仅用于协议。首条消息最多 64 KiB，设置对象最多 32 KiB，插件状态最多 2 KiB。不能等到输入流结束才开始处理。

```json
{"type":"start","bytes":0,"region":{"x":-1920,"y":-50,"width":640,"height":480},"settings":{"format":"GIF"}}
```

坐标以虚拟桌面物理像素为单位，左上角可为负，宽高为正。右、下边界不包含在选区内。捕获前核对当前显示器布局和 DPI，区域失效时告知用户重新框选。

| 发送方 | type | 行为 |
| --- | --- | --- |
| ST | start | 移除截图层后发送一次，设置的值均为字符串 |
| 插件 | ready | 10 秒内完成握手，等待用户确认 |
| 插件 | recording | 用户确认后开始采集 |
| 插件 | paused / resumed | 在采集中与暂停中切换 |
| 插件 | heartbeat | ready 后等待、采集、暂停、编码及预览时均可发送，建议每 5 秒一次。连续 15 秒没有状态或心跳时宿主终止进程 |
| ST | stop | 10 秒内停止采集并报告 stopped，随后可以编码、预览及保存。尚未开始时可直接 cancelled |
| 插件 | stopped | 已从录制或暂停状态停止采集并释放采集设备。此时可开始下一次采集。预览窗口应解除防截屏和置顶，以便截图 |
| ST | cancel | 放弃本次会话，包括预览中的结果。3 秒内报告 cancelled |
| 插件 | completed | 仅允许在 stopped 后发送，表示插件已自行完成保存 |
| 插件 | cancelled / error | 任意活动阶段均可结束。error 可附带 message，限 160 个字符的单行提示，禁止原文、路径和密钥 |

除 start 和 error 的附加字段外，消息仅含 type 与 bytes。例如 `{"type":"stop","bytes":0}`。成功或取消后只发送一条终态，关闭标准输出并在 3 秒内以退出码 0 结束。消息越界、状态乱序、提前断线、非零退出或额外数据均视为失败。插件进程由 Windows 作业对象托管。

## 本地联调

在两个仓库为同级目录时，从 st-plugins 根目录运行下列命令。使用普通用户权限并先退出其他 ST Dev 实例。

```powershell
cargo build --locked --manifest-path plugins/common/protocol/Cargo.toml --example session
$config = (Resolve-Path plugins/common/protocol/interactive.toml).Path
cargo run --locked --manifest-path ../st/Cargo.toml -- --dev-plugins $config
```

框选后按 F9。[模拟会话](../../plugins/common/protocol/examples/session.rs) 只演示消息往返，25 秒后自动结束，也可提前从托盘停止或取消。示例不会显示录屏工具栏、采集或保存文件。正式实现可直接使用 [Rust 编解码模块](../../plugins/common/protocol/src/interactive.rs)，把控制消息读取放在单独线程。示例未加入默认开发清单或正式发布表。
