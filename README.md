# ST 插件

本仓库用于开发和分发 [ST 截图工具](https://github.com/wannong719-ui/st) 的 Windows x64 插件。`plugins/` 保存插件源码，`catalog` 分支根目录保存签名目录，安装包通过 [GitHub Releases](https://github.com/wannong719-ui/st-plugins/releases) 发布。

## 安装与使用

新版 ST 在「设置 → 扩展管理」显示普通插件，在「设置 → 图文识别」管理 OCR 引擎。管理员模式下，ST 使用同一账户的普通用户权限运行签名插件。

- **ST v0.3.0 正式版**仍在读取旧目录。请在[插件发布页](https://github.com/wannong719-ui/st-plugins/releases)按插件名找到对应的 Release，展开 Assets 下载 `.stplugin`，然后在「扩展管理」逐个点击「导入插件」。安装包本身无需解压。
- **支持分类的客户端**进入上述页面时自动刷新目录。点击下载图标并确认安装。ST 从本地签名安装包加载已安装插件，仓库不可用、目录缓存丢失或插件下架后，仍可在重启后使用。

### ST v0.5.0 及以上版本

可安装二维码识别 v1.0.1、截图取词 v0.1.1、AI 翻译 v0.1.1 和 PaddleOCR v0.1.1。四个版本均在签名安装包内声明分类、图标和默认启用状态。已安装旧包的用户可以直接使用，也可以在对应页面的「⋯」菜单中选择「下载更新」。

### 首批 Windows x64 安装包

| 功能 | 版本与文件名 | 使用说明 |
| --- | --- | --- |
| 二维码识别 | `qrcode-1.0.0.stplugin` | 在本机读取选区中的二维码 |
| 截图取词 | `textpick-0.1.0.stplugin` | 截图时按 F6 选取文字，可用 Windows OCR |
| AI 翻译 | `translate-0.1.0.stplugin` | 在插件设置中配置翻译服务 |
| PaddleOCR | `paddleocr-0.1.0.stplugin` | 内含识别模型，可为取词和翻译提供离线文字识别 |

四个安装包均兼容 ST v0.3.0，可按需安装。安装并启用插件后即可使用。若要离线识别并选取文字，建议同时安装 PaddleOCR 和截图取词。AI 翻译仍需访问你配置的翻译服务。

以二维码识别插件（`st.qrcode`）为例，安装并启用后，按 `F1` 框选二维码，点击截图工具栏中的二维码图标。若已取消固定，可从「更多扩展」中找到它。也可以在扩展管理的「⋯」菜单中选择「从图片运行…」。

插件会收到选区或所选图片，并以当前用户权限运行。签名用于验证来源和文件完整性，插件仍可访问当前用户有权访问的文件和网络。

## PaddleOCR

[PaddleOCR](plugins/paddleocr)（`st.paddleocr`）是独立的离线识别引擎，使用 PP-OCRv5 Mobile 识别横排中英文。ST 在「设置 → 图文识别」统一选择引擎，截图取词、截图和图片翻译、F7 文字识别均使用这个设置。PaddleOCR 不占用单独的截图工具栏位置。在「图文识别」页面点击下载图标安装，通过「⋯」更新、回退或卸载。

- 安装并启用后默认优先使用 PaddleOCR。卸载当前引擎或无法取得普通用户权限时使用 Windows OCR。
- 默认开启「使用 Windows OCR 重试」。PaddleOCR 运行失败或未找到文字时，ST 会调用原有系统识别路径，需要安装对应的 Windows OCR 语言包。已有识别结果时不会自动纠错。
- 本机识别无需网络或 Python。引擎只接收图片，无法从调用参数获得翻译密钥。可使用 F7 测试当前引擎。

## 截图取词

[截图取词](plugins/textpick)（`st.textpick`）提供选词和复制设置，可独立安装，通过 ST 使用 PaddleOCR 或使用自带的 Windows OCR 路径。

1. ST Dev 按 **Ctrl+Shift+F1** 进入截图，按 **F6** 识别鼠标所在屏幕。先框选再按 F6 或点击「截图取词」只识别框内的原图，不包含后加的标注。
2. 绿色下划线表示可选文字。单击选词，双击选行，拖动可跨行选择，支持反向选择。按 **Ctrl+A** 全选。蓝色高亮表示当前选中内容。
3. 默认单次选词。按 **Ctrl+C** 或点击「复制」，成功后退出截图。复制前可重新选择。
4. 在「扩展管理 → 截图取词 → 设置」开启「多次选词」，复制后保留截图，再次选择时复用识别结果。按住 **Ctrl** 继续单击或拖选其他文字，多段按原文顺序合并，重叠部分只保留一次。
5. 多次模式下，按 **Ctrl+Shift+C** 或点「追加复制」可将新选择追加到本次取词上一次手动复制的内容末尾。首次追加只复制当前选择。普通复制重新开始累积，不读取剪贴板里的旧内容。多段和追加默认用换行分隔。
6. 按 **Enter** 复制当前选择并退出截图。按 **Esc**、**F6** 或右键返回原截图，结束本次取词并清除累积内容。拖动悬浮栏左侧把手可移动位置。

「选中文字自动复制」默认关闭。开启后，松开鼠标即可复制，单次模式随即退出截图，多次模式保留截图和手动追加的内容。设置中还可调整分隔符、下划线和复制提示。启用 AI 翻译后，点击悬浮栏的「翻译」会将所选文字传给已配置的翻译服务，无需再次识别图片。

PaddleOCR 在原图上按字间空隙调整中文边界。取词和截图翻译的 Windows OCR 路径共用 [OCR 预处理](plugins/common/ocr.rs)。英文词内优先根据字母间隙定位，无法区分时按词宽估算。小字密集时建议先框选目标区域再识别。

在扩展管理中选择「⋯ → 从图片运行…」会显示整张图片的识别文本。截图内调用使用 `--st-layout`，从标准输入读取 PNG。引擎返回 `{"lines":[[[10,20,80,42,false,"Hello"]]]}`。每行按阅读顺序排列，每个词依次给出左、上、右、下像素边界、是否前置空格和文字。坐标以原图左上角为原点，右、下边界不含，返回上限 2 MiB。

## AI 翻译

[AI 翻译](plugins/translate)（`st.translate`）将选中文字或默认引擎在本机识别出的文字提交给你指定的 OpenAI 兼容服务，不上传图片。仅在主动调用时发送文字。请确认服务可信，并避免选择包含隐私信息的区域。

### 在 ST 中配置

1. 本地调试时先运行 `.\Dev.ps1`。打开「设置 → 扩展管理 → AI 翻译 → 设置」。从截图工具栏首次使用时也可点击「去配置」，保存后点击「重新翻译」继续使用原图。
2. 填写 API 地址和 API Key。根地址会追加 `/v1/chat/completions`，带路径的地址会追加 `/chat/completions`，也可直接填完整接口地址。远程地址必须使用 HTTPS。HTTP 仅限 `127.0.0.1` 和 `localhost`。免密服务可留空密钥。修改已保存的地址时，请重新输入或清空旧密钥。
3. 点击「获取模型」从服务的 `/models` 接口选择模型，或手动填入支持非流式 Chat Completions 的模型名。可选源语言和目标语言，默认自动检测并译成简体中文。支持自定义提示词。新版 ST 默认左右对照显示原文和译文，「旧版截图显示原文」只影响旧版单栏展示。
4. 「测试连接」会使用当前表单向所选模型发送示例文字 `Hello` 和翻译提示词，服务商可能计费。测试不会上传图片，也不会保存修改。点击「保存」后，下次调用即生效。
5. 选择「⋯ → 从图片运行…」，或在 ST Dev 中按 **Ctrl+Shift+F1** 框选文字，再点工具栏上的翻译图标。译文可复制或保存。未识别到文字时不会调用模型。每次插件调用限时 20 秒。翻译失败不会触发重复识别或重新发送。
6. 在其他应用选中文字并按 **Ctrl+Alt+T**。可在「设置 → 快捷键」修改或清除该绑定。只读文字沿用截图目标语言，输入框自动检测源语言，默认译成英语。关闭「自动替换选区」可仅预览译文。

ST 通过 Windows UI Automation 读取单个选区，无需剪贴板。密码框、空选区不会请求模型。翻译时切换窗口、变更选区或无法确认可写时只显示译文。原生编辑框支持直接替换，其他可编辑控件使用 Unicode 输入，含控制字符或超过 4096 字节的译文仅预览。自绘控件可能不提供文本选区或不接受 Unicode 输入，可改用截图翻译。

ST 用 Windows DPAPI 加密保存配置。Dev、Beta、正式版和本地插件调试分别保存，切换渠道后需单独配置。不要把密钥写入源码或 `dev.toml`。旧版 [Configure-Translate.ps1](Configure-Translate.ps1) 只供无参数直接运行 EXE 时使用，ST 不会自动导入旧版共享配置。

## 本地调试

将 `st` 和 `st-plugins` 放在同一父目录，在 Windows x64 上安装 Rust MSVC 工具链、Visual Studio C++ 桌面开发工具和 Windows SDK。在本仓库根目录以普通用户身份运行 PowerShell 7.2 或更新版本。

| 命令 | 用途 |
| --- | --- |
| `.\Dev.ps1` | 编译二维码、截图取词、PaddleOCR 和翻译插件并启动 ST Dev。请先退出已运行的 ST Dev，Beta 和正式版可以继续运行 |
| `.\Dev.ps1 -NoHotkeys` | 启动 ST Dev，本次不注册全局快捷键。可从托盘截图或使用「⋯ → 从图片运行…」 |
| `.\Dev.ps1 -BuildOnly` | 仅重新编译本地插件。可在另一个终端运行，下一次调用立即生效 |
| `.\Dev.ps1 -Test` | 运行引擎、截图取词、模拟图片翻译、二维码联调和扩展管理测试。无需退出 ST，也无需密钥 |

启动后在「扩展管理」中选择「⋯ → 从图片运行…」，或按 Ctrl+Shift+F1 框选二维码后点击工具栏图标。调试信息写入标准错误流即可在启动终端查看。要在算法中长时间停留，可在 IDE 里调试 `reads_generated_qr` 单元测试。

新增插件时，在 `plugins/<slug>/` 创建项目，生成 `st-<slug>.exe`。在 [release/plugins.json](release/plugins.json) 按现有条目填写名称、描述、接口版本、最低 ST 版本、分类、图标和默认状态。调试时在 [dev.toml](dev.toml) 添加对应的 `[[plugins]]` 条目，指定相同信息、唯一 ID、三段版本号和 EXE 相对路径，然后运行 `.\Dev.ps1 -BuildOnly` 并点击「重载配置」。路径以配置所在目录为基准，不能指向目录外。重载失败时保留上次成功载入的配置。修改 EXE 无需重载或递增版本号。

本地插件会以当前用户权限运行，**仅加载自己信任的程序**。只有 Debug 版 ST 显式指定 `--dev-plugins` 后才会读取这份配置。开发设置和历史记录使用独立的 `ST-Dev` 目录，签名目录、正式插件及其备份保持不变。

### 插件分类和离线运行

- `category` 为 `extension` 时进入扩展管理，支持下文的图片插件接口 v1 或可配置接口 v2。`ocr` 进入文字识别，需实现 v1 图片识别和 `--st-layout` 取词接口。
- `icon` 从 `extension`、`ocr`、`qrcode`、`textpick`、`translate` 中选取。图标只影响显示，不授予快捷键或访问其他插件配置的权限。
- `default_enabled` 是布尔值。首次安装和重装时应用，更新和回退保留用户选择。默认启用的 OCR 引擎在安装后自动选中。
- 以上字段随 `manifest.json` 签名并保存在安装包内。签名目录的 `plugins` 保留旧客户端可用的版本，`plugins_v2` 存放新版清单。支持分类的 ST 从两组中选择每个 ID 的最高兼容版本。已安装插件以本地清单为准。
- 使用现有接口添加插件无需修改 ST。新增宿主能力或交互协议时需要客户端支持。若 GitHub 标签规则按插件名限制创建权限，还需为新标签检查发布权限。

## 开发图片插件

ST 插件接口 v1 支持 `image-to-text`。每次调用时，ST 启动一个独立进程，发送一张图片并读取文本结果。可参考[二维码识别源码](plugins/qrcode/src/main.rs)。

| 项目 | 要求 |
| --- | --- |
| 运行环境 | Windows x64，自包含的单个 EXE |
| 插件 ID | 以 `st.` 开头，后缀为 1 至 32 个小写字母、数字或连字符，首字符为字母 |
| 标准输入 | 一张 PNG 图片的原始字节，读到 EOF 为止 |
| 标准输出 | 单个 UTF-8 JSON 对象，最多 64 KiB，不混入日志 |
| 结束条件 | 20 秒内完成，成功时退出码为 0 |

识别成功时，标准输出示例如下。

```json
{"text":"https://example.com"}
```

没有识别结果时返回 `{"text":""}`。执行失败时返回非零退出码，可向标准输出写入 `{"error":"请检查翻译配置"}`。错误提示限 100 个字符，不能含控制字符、密钥或用户原文。

### 可配置插件接口 v2

在 `dev.toml` 的插件条目设置 `configurable = true`。发布时在 [插件清单配置](release/plugins.json) 中将 `api_version` 设为 2。v1 保持原有调用方式，不显示设置入口。

参考翻译插件的 [settings.json](plugins/translate/settings.json)。ST 只在用户打开设置或首次使用时读取字段声明。每次操作都启动独立进程，标准输入和输出使用 UTF-8，密钥只通过标准输入传递。各项值都是字符串，含开关的 `"true"` 和 `"false"`。

| 参数 | 标准输入 | 成功响应 |
| --- | --- | --- |
| `--st-schema` | 空 | 配置声明 JSON，包含 `fields`，可选 `test` 和 `note` |
| `--st-options=<字段键>` | 未保存的配置 JSON | `{"options":["a","b"]}` |
| `--st-test` | 未保存的配置 JSON | `{"ok":true}` |
| `--st-run` | 一行紧凑配置 JSON、一个 LF，接 PNG 原始字节 | `{"text":"译文"}` |

以下两项为 `st.translate` 的附加入口。标准输入为一行紧凑配置 JSON、一个 LF 和最多 48 KiB 的 UTF-8 原文。默认返回 `{"text":"译文"}`，不拼接原文。

- `--st-text` 使用截图和只读目标语言。对照翻译在自动检测时可临时传入 `"report_source":"true"`，插件在同一次模型请求中获取原文语种，返回示例为 `{"text":"你好","detected_source":"英语"}`。不支持的语种、混合语言或纯文本回复会省略 `detected_source`。此字段不写入译文。
- `--st-input` 使用 `input_target`，旧配置默认英语。是否自动替换由 ST 根据 `auto_replace` 和选区状态判断。

声明支持 1 至 9 个字段，最多分为两组。字段需提供唯一的 `key`、`label` 和 `kind`。类型有 `text`、`url`、`secret`、`choice`、`toggle`。可用 `section` 开始分组，`required` 标明必填，`hint` 提供示例。`choice` 需提供 `choices` 和有效的 `default`，开关需指定默认值。动态选项用 `text` 加 `fetch: true`，支持手动输入。配置 JSON 上限 32 KiB。插件不得把密钥、原文或原始接口响应写入错误消息或日志。

### 安装包格式

`.stplugin` 是 ZIP 文件，根目录只能包含以下三个文件。

| 文件 | 内容 |
| --- | --- |
| `manifest.json` | 插件信息、版本、最低 ST 版本、平台、接口版本、动作和 EXE 的 SHA-256 |
| `signature.sig` | 对清单原始字节生成的 RSA-3072 签名，使用 PKCS#1 v1.5 和 SHA-256 |
| `plugin.exe` | 插件可执行文件 |

安装包和 EXE 各自不得超过 64 MiB，清单不得超过 8 KiB。ST 在安装和每次运行时校验 EXE。

## 维护与发布

[Plugin tests](.github/workflows/plugins.yml) 在源码分支推送和 PR 上检查已登记的插件及发布脚本。仓库所有者合并带插件版本标记的 PR 后，GitHub Actions 自动打包、发布并更新签名目录。

| 插件 | 首次标签 | 插件接口 | 最低 ST 版本 |
| --- | --- | --- | --- |
| 二维码识别 | `qrcode-v1.0.0` | v1 | 0.1.0 |
| AI 翻译 | `translate-v0.1.0` | v2 | 0.3.0 |
| 截图取词 | `textpick-v0.1.0` | v2 | 0.3.0 |
| PaddleOCR | `paddleocr-v0.1.0` | v1 | 0.3.0 |

### 维护者配置

- 保持 `main` 仅允许所有者写入。私有 GitHub App 只安装到本仓库，授予 Contents 读写权限，并在规则集中允许它创建已登记插件的标签、创建和更新 `catalog`。禁止应用修改或删除标签、删除目录分支或强制推送。默认的 `GITHUB_TOKEN` 只读。
- 将 GitHub 环境 `plugin-release` 限制为仅允许 **分支** `main`。在该环境配置 `ST_PLUGIN_SIGNING_KEY`。请勿在仓库级别另存一份。合并前审查工作流和签名脚本。
- 在同一个环境保存变量 `ST_RELEASE_APP_ID` 和私钥 Secret `ST_RELEASE_APP_KEY`。发布任务按需申请仅本仓库有效的短期令牌。本仓库 `release/publisher.blob` 必须与 ST 的 `plugin-kit/publisher.blob` 一致。插件私钥与主程序私钥分开保管。
- 仅在首次配置密钥或本机应急发布时，使用最初保存插件密钥的 Windows 账户、PowerShell 7.4 或更新版、Git、已登录所有者账号的 GitHub CLI 和本机的 `%LOCALAPPDATA%\ST-Publisher\plugin-rsa.dpapi`。

在仓库根目录执行 `.\release\Set-PluginSecret.ps1` 验证密钥。仅在尚未配置环境密钥时加 `-Upload`，脚本会先检查分支限制，并拒绝覆盖已有密钥。

### 发布一个或多个插件

在合并到 `main` 之前编辑 **PR 标题**，检查 `version` 任务摘要。不要先手动推送标签。

| PR 标题示例 | 合并后的行为 |
| --- | --- |
| `优化截图取词` | 只测试 |
| `[translate-v0.1.0] 增加翻译功能` | 打包翻译插件 |
| `[translate-v0.2.0][textpick-v0.1.1] 改进联动` | 并行打包两个插件 |

每个插件在同一标题里只能出现一次，版本独立递增，只接受无前导零的三段式版本号。测试矩阵从发布配置自动生成。新增插件时同步更新本地调试配置，并核对标签保护规则。合并后不要改标题。流程仅接受与本次推送提交匹配、由所有者合并的 PR。直接推送没有对应 PR 时不会打包。

1. [Plugin release](.github/workflows/release.yml) 编译、测试选中的插件。全部通过后，签名任务生成并校验 `.stplugin`，上传到本次运行的 `signed-plugins`。
2. [Plugin publish](https://github.com/wannong719-ui/st-plugins/actions/workflows/publish.yml) 自动核对打包记录、合并提交、版本和安装包签名。预检目录后一次推送本批标签，逐个创建并回读校验 Release，最后签名并提交到 `catalog`。完成后重新进入新版 ST 的「扩展管理」或「图文识别」页面。

### 补发与恢复

部分 Release 可能在失败前已经公开。在原始产物过期前，由所有者打开 **Actions → Plugin publish → Run workflow**，选择 `main`，填写成功的 **Plugin release** 运行编号。补发复用原始安装包，无需重新编译。已存在的标签必须指向同一提交，附件内容必须相同。目录推送冲突会重新合并，最多尝试五次。不要移动标签、替换同名附件或手工修改签名目录。

若需在本机应急处理，可在仓库根目录执行以下命令。第一条脚本命令只下载、验签并显示哈希，第二条会公开发布。

```powershell
$runId = Read-Host '输入 Plugin release 运行编号'
.\release\Complete-Release.ps1 -RunId $runId
.\release\Complete-Release.ps1 -RunId $runId -Publish
```

### 本地校验

```powershell
# 使用临时密钥和本地 Git 仓库测试，不会发布
.\release\Test-Release.ps1
.\release\Test-Release.ps1 -UseBuilds

# 已发布后，指定 catalog 分支的独立检出目录
.\Test-Catalog.ps1 -Directory ..\st-plugins-catalog
.\Test-Catalog.ps1 -Directory ..\st-plugins-catalog -PackagePath .\out\translate-0.1.0.stplugin
```

### PaddleOCR 构建依赖

PaddleOCR 插件的 EXE 内置两份模型、识别字典和 ONNX Runtime。首次编译由 [build.rs](plugins/paddleocr/build.rs) 使用系统 curl 从 [RapidOCR v3.10.0](https://www.modelscope.cn/models/RapidAI/RapidOCR/files?Revision=v3.10.0) 获取移动版 ONNX 文件，校验 SHA-256 后缓存到 `plugins/paddleocr/target/paddle/`。也可提前放入校验值匹配的 `det.onnx` 和 `rec.onnx`。ort-sys 首次构建另需下载静态推理库。第三方许可见 [说明文件](plugins/paddleocr/THIRD-PARTY-NOTICES.txt) 或运行 `st-paddleocr.exe --licenses`。

运行使用 CPU，无需另放模型或 onnxruntime.dll。当前 Windows x64 构建依赖系统 DirectML、DXCore 和 Microsoft Visual C++ 2015–2022 x64 运行库。若系统缺少必需的 DLL，PaddleOCR 无法启动，ST 可按设置回退到系统识别。
