# ST 插件开发指南 · API v3

官方和第三方插件都必须声明整数 `api_version: 3`，并使用同一套消息格式。开发前请核对[本地导入支持范围](#本地导入支持范围)。ST 0.8.0 起必须同时声明 `capability`。第三方可以替代所有官方扩展，用户可在 ST 内移交快捷键、选择默认引擎和翻译扩展。

在「设置 → 扩展管理」点击右上角的「⋯」，可以导入本地扩展、查看扩展开发文档或打开扩展目录。早期版本没有这个菜单。前三个示例可以独立运行，无需安装 ST，也不会读取剪贴板、截取屏幕或上传数据。官方插件的迁移要求见[迁移说明](migration.md)。

要做一个插件，先选一种输入和一种结果。一个包提供一个操作，作者可以用任何能编译为独立 Windows x64 EXE、能读写二进制标准流的语言。ST 管理入口、设置、启动、结果展示和退出。开发者维护自己的业务、安装包和发布渠道。

| 想做什么 | 输入 → 结果 | 从这里开始 |
|---|---|---|
| 处理选中的文字 | text → text | [问候示例](../../examples/hello-world/main.rs) |
| 从图片获取信息 | image → text | [读取图片宽高](../../examples/image-to-text/main.rs) |
| 添加水印或修改图片 | image → image | [翻转图片并报告进度](../../examples/image-to-image/main.rs) |
| 提供 OCR 或截图取词 | image → text、词框 | [OCR](../../examples/providers/ocr.json) · [取词](../../examples/providers/textpick.json) |
| 提供截图翻译、划词与输入翻译 | text → text | [翻译清单](../../examples/providers/translate.json) · [离线协议演示](../../examples/providers/main.rs) |
| 合成或提取水印 | image → image | [水印清单](../../examples/providers/watermark.json) · [实现](../../plugins/watermark/src/main.rs) |
| 长截图、GIF 和 MP4 录屏 | region → file | [交互会话](interactive.md) · [本地清单](../../examples/providers/interactive.json) |

## 打包并运行第一个本地扩展

以「图片尺寸」为例。在 Windows x64 上安装支持 Rust 2024 的稳定工具链和 PowerShell 7.4 或更高版本。进入 `st-plugins` 仓库根目录，运行以下命令。

```powershell
cargo build --locked --manifest-path ./examples/Cargo.toml --bin image-to-text
./examples/New-LocalPlugin.ps1 -Manifest ./examples/image-to-text/manifest.json -Executable ./examples/target/debug/image-to-text.exe -OutputDirectory ./examples/target/packages
```

1. 以普通用户身份启动 ST。在「设置 → 扩展管理」点击右上角的「⋯ → 导入本地扩展…」，选择 `examples\target\packages\example.image-to-text-1.1.0.stplugin`。核对脚本输出的 SHA-256，确认导入。
2. 找到带「本地」标签的「图片尺寸」，手动启用。从「⋯ → 从图片运行…」选一张图片，检查返回的宽高。也可以按 F1 框选后从工具栏运行。
3. 换成自己的 [manifest.json](../../examples/image-to-text/manifest.json) 和独立的 Windows x64 EXE。将 ID 改为自己的标识，例如 `alice.image-size`，两段均以小写英文字母开头，仅使用小写英文字母、数字和短横线。保留 `st.*` 给官方。目标程序接收 `--st-v3`，通过标准输入和标准输出交换[二进制消息](protocol.md)。打包时脚本计算程序摘要，不运行 EXE。
4. 将生成的包和整包 SHA-256 提供给用户。更新时保持 ID 不变、提高版本号。用户需要重新确认、启用和配置。包内不要放真实密钥。安装和信任边界见[安装包与安全](security.md)。

### 本地导入支持范围

按[功能对照表](manifest.md#输入与入口)选择能力。导入的是一个 `.stplugin`，含一份清单、一个 Windows x64 EXE 和可选图标。普通权限运行，没有系统沙箱。作者须如实声明联网情况。ST 在导入或替换时统一提醒用户。开启自动处理需单独确认。

以下示例用同一个 EXE 验证识别、词框、翻译、连接测试和动态选项。演示程序只返回固定数据，请勿用于实际识别或翻译。

```powershell
cargo build --locked --manifest-path ./examples/Cargo.toml --bin providers
foreach ($name in 'ocr','textpick','translate') {
    ./examples/New-LocalPlugin.ps1 -Manifest "./examples/providers/$name.json" -Executable ./examples/target/debug/providers.exe -OutputDirectory ./examples/target/packages
}
cargo build --locked --manifest-path ./plugins/common/protocol/Cargo.toml --example session
./examples/New-LocalPlugin.ps1 -Manifest ./examples/providers/interactive.json -Executable ./plugins/common/protocol/target/debug/examples/session.exe -OutputDirectory ./examples/target/packages
cargo build --locked --manifest-path ./plugins/watermark/Cargo.toml
./examples/New-LocalPlugin.ps1 -Manifest ./examples/providers/watermark.json -Executable ./plugins/watermark/target/debug/st-watermark.exe -OutputDirectory ./examples/target/packages
```

导入后，在「图文识别」选择示例识别，在「扩展管理」启用示例取词和示例翻译。截图后使用取词，或在翻译菜单选择「设为默认翻译」。模拟会话可从托盘停止或取消，水印示例会实际处理图片。

## 快速验证

在 st-plugins 仓库根目录使用 PowerShell 7.4 或更新版和支持 Rust 2024 的稳定版工具链。第一次构建需要取得 Cargo.lock 指定的依赖。

```powershell
./examples/Test-Manifests.ps1
cargo test --manifest-path examples/Cargo.toml --locked --test protocol
```

第一条检查八个清单，并用无效样本检查校验规则。第二条编译三个独立进程，由[模拟宿主](../../examples/tests/protocol.rs)写入真实二进制请求，读取返回消息，验证输出和错误。测试图只含两个不同透明度的像素。若只想试一个示例，可以运行以下命令。

```powershell
cargo test --manifest-path examples/Cargo.toml --locked --test protocol utf8_text_has_one_final_reply
```

## 开发自己的单次插件

1. 选一个示例，复制其 [manifest.json](../../examples/image-to-image/manifest.json)。更换作者、ID、名称、版本、入口和数据类型。上面的本地导入支持范围列出了当前可用的组合。
2. 按[清单规则](manifest.md)声明设置。地址和密钥等由用户提供，禁止把真实密钥放在示例或安装包内。
3. 实现 [plugin.exe --st-v3](protocol.md)，从标准输入读取一条请求，返回零到多条进度和恰好一条最终消息，然后退出。Rust 示例共用[消息读写代码](../../examples/src/lib.rs)，无须将其作为运行时依赖。
4. 用 [JSON Schema](manifest.schema.json) 检查必填字段和结构，另按[安装与安全](security.md)核对文件内容、来源和语义。结构校验不验证发布者身份。可在仓库根目录检查自己的第三方开发清单。

   ```powershell
   ./examples/Test-Manifests.ps1 -Manifest ./examples/image-to-image/manifest.json
   ```
5. 对照[错误码表](errors.md)分别测试成功、无结果、配置错误、用户取消和进程异常。将调试输出写入标准错误，标准输出只写协议消息。

## 范围

ST 注册并管理快捷键，单次任务执行后退出。用户主动发起的交互会话可拥有独立窗口。禁止后台常驻。图片扩展仅在用户主动开启自动处理后参与复制、保存及贴图。暂不接受链接结果、文件字段、脚本入口、贴图和历史事件订阅。

- [清单、入口与设置](manifest.md)
- [单次调用协议](protocol.md)
- [错误码与取消](errors.md)
- [安装包与安全](security.md)
- [官方插件迁移](migration.md)
- [屏幕选区会话](interactive.md)
