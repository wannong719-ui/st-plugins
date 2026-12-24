# ST 插件开发指南 · API v3

**ST v0.6.0 只支持 API v3。** 官方和第三方插件都必须声明整数 `api_version: 3`，并使用同一套消息格式。没有旧协议适配器，也不会在调用失败后尝试旧入口。

正式版 ST v0.6.0 支持四个官方识别和翻译插件。ST v0.6.1 增加了图片结果预览，可用[添加水印](../../plugins/watermark/src/main.rs)联调。ST v0.7.0 起支持官方交互插件，第三方导入、文件字段和链接结果仍是协议设计。以下示例可以独立运行，不需要安装 ST，不会读取剪贴板、截取屏幕或上传数据。迁移要求见[官方插件迁移](migration.md)。

要做一个插件，先选一种输入和一种结果。一个包提供一个操作，作者可以用任何能编译为独立 Windows x64 EXE、能读写二进制标准流的语言。ST 管理入口、设置、启动、结果展示和退出。开发者维护自己的业务、安装包和发布渠道。

| 想做什么 | 输入 → 结果 | 从这里开始 |
|---|---|---|
| 处理选中的文字 | text → text | [问候示例](../../examples/hello-world/main.rs) |
| 从图片获取信息 | image → text | [读取图片宽高](../../examples/image-to-text/main.rs) |
| 添加水印或修改图片 | image → image | [翻转图片并报告进度](../../examples/image-to-image/main.rs) |
| 上传图片并返回链接 | image → url | [消息示例](protocol.md#链接结果) |
| 长截图、GIF 和 MP4 录屏 | region → file | [交互会话与模拟示例](interactive.md)，仅限指定官方插件 |

## 快速验证

在 st-plugins 仓库根目录使用 PowerShell 7.4 或更新版和支持 Rust 2024 的稳定版工具链。第一次构建需要取得 Cargo.lock 指定的依赖。

```powershell
./examples/Test-Manifests.ps1
cargo test --manifest-path examples/Cargo.toml --locked --test protocol
```

第一条检查三个清单，并用无效样本检查校验规则。第二条编译三个独立进程，由[模拟宿主](../../examples/tests/protocol.rs)写入真实二进制请求，读取返回消息，验证输出和错误。测试图只含两个不同透明度的像素。若只想试一个示例，可以运行以下命令。

```powershell
cargo test --manifest-path examples/Cargo.toml --locked --test protocol utf8_text_has_one_final_reply
```

## 开发自己的单次插件

1. 选一个示例，复制其 [manifest.json](../../examples/image-to-image/manifest.json)。更换作者、ID、名称、版本、入口和数据类型。官方插件从 ST v0.6.0 接入，第三方导入尚未开放。
2. 按[清单规则](manifest.md)声明设置。地址、密钥、文件等由用户提供，禁止把真实密钥放在示例或安装包内。
3. 实现 [plugin.exe --st-v3](protocol.md)，从标准输入读取一条请求，返回零到多条进度和恰好一条最终消息，然后退出。Rust 示例共用[消息读写代码](../../examples/src/lib.rs)，无须将其作为运行时依赖。
4. 用 [JSON Schema](manifest.schema.json) 检查必填字段和结构，另按[安装与安全](security.md)核对文件内容、来源和语义。结构校验不验证发布者身份。可在仓库根目录检查自己的第三方开发清单。

   ```powershell
   ./examples/Test-Manifests.ps1 -Manifest ./examples/image-to-image/manifest.json
   ```
5. 对照[错误码表](errors.md)分别测试成功、无结果、配置错误、用户取消和进程异常。将调试输出写入标准错误，标准输出只写协议消息。

## 范围

第三方首期只接受用户主动发起的单次任务。插件不自动订阅截图、保存、复制或剪贴板事件，不在后台待命，也不自动调用其他插件。官方目录不收录第三方包。图床等服务由第三方自行实现，协议只规定如何交付图片和接收链接。

- [清单、入口与设置](manifest.md)
- [单次调用协议](protocol.md)
- [错误码与取消](errors.md)
- [安装包与安全](security.md)
- [官方插件迁移](migration.md)
- [屏幕选区会话](interactive.md)
