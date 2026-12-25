# ST 插件

本仓库用于开发和分发 [ST 截图工具](https://github.com/wannong719-ui/st) 的 Windows x64 插件。`plugins/` 保存插件源码，`catalog` 分支的 `v3.4/`（ST 0.8.0）、`v3.3/`、`v3.2/`、`v3.1/` 和 `v3/` 保存签名目录，安装包通过 [GitHub Releases](https://github.com/wannong719-ui/st-plugins/releases) 发布。

> 二维码识别 v2.0.0、截图取词 v0.2.0、AI 翻译 v0.2.0 和 PaddleOCR 极速版、标准版 v0.3.0 使用 [API v3](docs/v3/README.md)，要求 **ST v0.6.0 或更高版本**。高精度版需要支持新版目录的 ST v0.6.4 或更高版本。v0.5.5 及更早版本继续使用原有插件。详见[迁移说明](docs/v3/migration.md)。

## 安装与使用

**想开发自己的扩展？** 从 [API v3 开发指南](docs/v3/README.md) 开始。选一个[示例](examples)，编译并使用[本地打包脚本](examples/New-LocalPlugin.ps1)生成 `.stplugin`，即可在支持本地导入的 ST 中通过「设置 → 扩展管理 → 右上角 ⋯ → 导入本地扩展…」试用。无需申请官方签名或上架官方目录。

ST 0.8.0 根据清单中的 `capability` 选择功能。第三方可以实现同样的识别引擎、截图取词、翻译、水印、长截图和录屏。参阅[能力与入口对照表](docs/v3/manifest.md#输入与入口)和[八个示例](examples)。下文中的版本号对应历次功能首发，0.8.0 需要按[迁移说明](docs/v3/migration.md)重新打包。

进入「扩展管理」或「图文识别」时，ST 会刷新签名目录。安装后即使 GitHub 不可用或目录缓存损坏，仍可从本地加载已签名的 v3 包。旧包在新版 ST 中需要重新下载，原设置、排序及引擎偏好保留。管理员模式下，签名插件由同一账户的普通权限进程运行。

## 屏幕录制

`st.recording` v0.1.1 面向 ST v0.7.0 及以上版本，可在「设置 → 扩展管理」中下载安装。框选后按 **F9**，在浮动栏中选择 MP4 或 GIF，再点最右侧的红色圆圈开始录制。插件仅在本机采集。视频可选录系统声音和麦克风，默认均关闭。停止后预览并另存为。详见[使用与验证说明](plugins/recording/README.md)。

## 长截图

[`st.scroll` v0.1.0](plugins/scroll/README.md) 适用于 ST v0.7.0 及以上版本，可在「设置 → 扩展管理」中下载安装。截图框选后按 **F8**，可从页面中间开始上下滚动。插件在本地自动拼接，尽量只保留一次固定顶栏和底部输入框。预览旁的绿色标记显示当前位置。可撤销、标注、复制原图或保存 PNG。

## PaddleOCR

[PaddleOCR](plugins/paddleocr) 在本机离线提取截图和图片中的横排文字，不上传图片。三个版本可以独立下载、更新和卸载，也可以同时安装。

| 版本 | 插件 ID | 模型 | 适用场景 |
|---|---|---|---|
| 极速版 | `st.paddleocr-tiny` | PP-OCRv6 Tiny | 快速取词和短句，内存占用较低，不支持日文 |
| 标准版（推荐） | `st.paddleocr` | PP-OCRv6 Small | 日常截图，支持简繁中文、英文、日文等 50 种语言 |
| 高精度版 | `st.paddleocr-medium` | PP-OCRv6 Medium | 密集文字和复杂图片，识别耗时较长 |

标准版沿用旧版插件 ID。更新后保留原有引擎选择，首次安装新档位时自动选中该档。ST 在「设置 → 图文识别」统一选择引擎，截图取词、截图和图片翻译、F7 文字识别均使用这个设置。PaddleOCR 不占用单独的截图工具栏位置。在「图文识别」页面点击下载图标安装，通过「⋯」更新、回退或卸载。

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

在扩展管理中选择「⋯ → 从图片运行…」会显示整张图片的识别文本。截图取词使用 v3 `layout` 消息接收 PNG，响应正文包含词框。引擎返回 `{"lines":[[[10,20,80,42,false,"Hello"]]]}`。每行按阅读顺序排列，每个词依次给出左、上、右、下像素边界、是否前置空格和文字。坐标以原图左上角为原点，右、下边界不含，返回上限 2 MiB。

## AI 翻译

[AI 翻译](plugins/translate)（`st.translate`）将选中文字或默认引擎在本机识别出的文字提交给你指定的 OpenAI 兼容服务，不上传图片。仅在主动调用时发送文字。请确认服务可信，并避免选择包含隐私信息的区域。

### 在 ST 中配置

1. 本地调试时先运行 `.\Dev.ps1`。打开「设置 → 扩展管理 → AI 翻译 → 设置」。从截图工具栏首次使用时也可点击「去配置」，保存后点击「重新翻译」继续使用原图。
2. 填写 API 地址和 API Key。根地址会追加 `/v1/chat/completions`，带路径的地址会追加 `/chat/completions`，也可直接填完整接口地址。远程地址必须使用 HTTPS。HTTP 仅限 `127.0.0.1` 和 `localhost`。免密服务可留空密钥。修改已保存的地址时，请重新输入或清空旧密钥。
3. 点击「获取模型」从服务的 `/models` 接口选择模型，或手动填入支持非流式 Chat Completions 的模型名。可选源语言和目标语言，默认自动检测并译成简体中文。支持自定义提示词。ST 默认左右对照显示原文和译文。
4. 「测试连接」会使用当前表单向所选模型发送示例文字 `Hello` 和翻译提示词，服务商可能计费。测试不会上传图片，也不会保存修改。点击「保存」后，下次调用即生效。
5. 选择「⋯ → 从图片运行…」，或在 ST Dev 中按 **Ctrl+Shift+F1** 框选文字，再点工具栏上的翻译图标。译文可复制或保存。未识别到文字时不会调用模型。每次插件调用限时 20 秒。翻译失败不会触发重复识别或重新发送。
6. 在其他应用选中文字并按 **Ctrl+Alt+T**。可在「设置 → 快捷键」修改或清除该绑定。只读文字沿用截图目标语言，输入框自动检测源语言，默认译成英语。关闭「自动替换选区」可仅预览译文。

ST 通过 Windows UI Automation 读取单个选区，无需剪贴板。密码框、空选区不会请求模型。翻译时切换窗口、变更选区或无法确认可写时只显示译文。原生编辑框支持直接替换，其他可编辑控件使用 Unicode 输入，含控制字符或超过 4096 字节的译文仅预览。自绘控件可能不提供文本选区或不接受 Unicode 输入，可改用截图翻译。

ST 用 Windows DPAPI 加密保存配置。Dev、Beta、正式版和本地插件调试分别保存，切换渠道后需单独配置。不要把密钥写入源码或 `dev.toml`。

## 水印（ST v0.6.1 起）

在扩展管理中安装水印，按 **F1**（开发版 **Ctrl+Shift+F1**） 框选，点击「水印」。也可以在「扩展管理 → 水印 → ⋯ → 从图片运行…」打开本地图片。

- 在预览右侧编辑 1 至 48 个字的单行文字。「隐藏水印」默认关闭，截图直接显示五点分布的「仅供预览」。打开后只嵌入隐藏图案。旧开发版同时开启两种水印的设置会转为仅隐藏。
- 两种模式均支持居中、三点、五点、交错、平铺和四个角，可以调整方向。仅平铺时显示间距。颜色和不透明度只影响明水印。字号可选「自动」、常用字号或输入 8 至 256 的整数像素。空间不足时插件会缩小字号。
- 开启隐藏水印后，点击「显示水印」可以预览排版，点击「返回实际效果」查看输出图片。预览层不会出现在复制、保存和贴图结果中。预览始终从原图生成。修改只对当前图片生效，点「设为默认」保存文字和样式，保留原来的自动添加开关。可以复制、保存或贴图。
- 在「扩展管理 → 水印 → ⋯」开启「自动处理截图」后，截图复制、保存和贴图会自动应用默认水印。插件停用时自动添加也停用。截图历史保留原图，OCR、翻译和其他插件使用原图。处理失败会阻止本次输出。
- 在「扩展管理 → 水印 → ⋯ → 提取隐藏水印…」选择图片。预览里的「提取原图水印」也只检查输入原图。提取成功会打开黑白图案，可复制、保存或贴图。早期开发版只嵌入了文字，这些图片仍可提取文字。隐藏水印没有加密，不能作为来源证明。建议保存为 PNG。JPEG 压缩、裁剪、缩放和重新截图都可能导致无法提取。图案过大时会降低嵌入的位图分辨率，提取时仍按原来的尺寸和位置展示。面积或不透明区域不足时请缩短文字或扩大选区。
- 水印插件离线运行，不读取源文件路径。普通权限下进程按需启动，空闲约 30 秒退出。管理员模式仍通过普通用户代理单次调用。主程序仅缓存最近一份符合大小限制的明水印图层，插件在进程内复用最近一份压缩图案。

水印使用 v3 的 `output = "image"`。ST 0.8.0 只读取 `catalog/v3.4`。ST 0.7.x 读取 `catalog/v3.3`，支持[屏幕选区会话](docs/v3/interactive.md)。ST v0.6.4 读取 `catalog/v3.2`，不含交互插件。旧版 ST 继续读取 `catalog/v3.1`，其中不收录超过 64 MiB 的高精度版。`catalog/v3` 保留给 ST v0.6.0，仅收录文字输出插件。

## 本地调试

将 `st` 和 `st-plugins` 放在同一父目录，在 Windows x64 上安装 Rust MSVC 工具链、Visual Studio C++ 桌面开发工具和 Windows SDK。在本仓库根目录以普通用户身份运行 PowerShell 7.2 或更新版本。

| 命令 | 用途 |
| --- | --- |
| `.\Dev.ps1` | 编译二维码、截图取词、PaddleOCR、翻译、水印和屏幕录制插件并启动 ST Dev。请先退出已运行的 ST Dev，Beta 和正式版可以继续运行 |
| `.\Dev.ps1 -NoHotkeys` | 启动 ST Dev，本次不注册全局快捷键。可从托盘截图或使用「⋯ → 从图片运行…」 |
| `.\Dev.ps1 -BuildOnly` | 仅重新编译本地插件。可在另一个终端运行，下一次调用立即生效 |
| `.\Dev.ps1 -Test` | 运行插件单元测试和 ST 联调，覆盖录屏、长截图和扩展管理，不采集桌面或声音。无需退出 ST，也无需密钥 |

启动后在「扩展管理」中选择「⋯ → 从图片运行…」，或按 Ctrl+Shift+F1 框选二维码后点击工具栏图标。调试信息写入标准错误流即可在启动终端查看。要在算法中长时间停留，可在 IDE 里调试 `reads_generated_qr` 单元测试。

新增插件时，在 `plugins/<slug>/` 创建项目，生成 `st-<slug>.exe`。在 [release/plugins.json](release/plugins.json) 按现有条目填写名称、描述、接口版本、最低 ST 版本、分类、图标和默认状态。调试时在 [dev.toml](dev.toml) 添加对应的 `[[plugins]]` 条目，指定相同信息、唯一 ID、三段版本号和 EXE 相对路径，然后运行 `.\Dev.ps1 -BuildOnly` 并点击「重载配置」。路径以配置所在目录为基准，不能指向目录外。重载失败时保留上次成功载入的配置。修改 EXE 无需重载或递增版本号。

本地插件会以当前用户权限运行，**仅加载自己信任的程序**。只有 Debug 版 ST 显式指定 `--dev-plugins` 后才会读取这份配置。开发设置和历史记录使用独立的 `ST-Dev` 目录，签名目录、正式插件及其备份保持不变。

### 插件分类和离线运行

- `dev.toml` 必填 `api_version = 3`。需要设置页时指定相对路径，例如 `settings = "plugins/translate/settings.json"`。发布工具把设置声明写入签名清单，打开设置不运行插件。
- `category` 为 `extension` 时进入扩展管理，`ocr` 进入图文识别。`icon` 在签名清单中对应 `builtin_icon`。`default_enabled` 仅应用于新安装。
- 官方包使用 `st.*`，完整目录文件为 `v3.4/index.json` 和 `v3.4/index.sig`。每个 ID 仅出现一次。独立开发示例、配置和消息格式见 [API v3 开发指南](docs/v3/README.md)。

## 维护与发布

[Plugin tests](.github/workflows/plugins.yml) 在源码分支推送和 PR 上检查已登记的插件及发布脚本。仓库所有者合并带插件版本标记的 PR 后，GitHub Actions 自动打包、发布并更新签名目录。

ST 0.8.0 使用独立的 `v3.4` 签名目录。首次发布时，九个官方扩展均须使用高于已有标签的新版本号，并声明最低主程序版本为 `0.8.0`。保留旧目录和已发布的附件，禁止复用旧标签。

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
.\Test-Catalog.ps1 -Directory ..\st-plugins-catalog\v3
.\Test-Catalog.ps1 -Directory ..\st-plugins-catalog\v3 -PackagePath .\out\translate-0.1.0.stplugin
```

### PaddleOCR 构建依赖

PaddleOCR 插件的 EXE 内置两份模型、识别字典和 ONNX Runtime。首次编译由 [build.rs](plugins/paddleocr/build.rs) 使用系统 curl 从 [RapidOCR v3.10.0](https://www.modelscope.cn/models/RapidAI/RapidOCR/files?Revision=v3.10.0) 获取三档共六份 ONNX 文件，校验 SHA-256 后缓存到 `plugins/paddleocr/target/paddle/`。也可提前放入校验值匹配的 `PP-OCRv6_{det,rec}_{tiny,small,medium}.onnx` 文件。三个可执行文件各自只包含对应档位的一对模型。ort-sys 首次构建另需下载静态推理库。第三方许可见 [说明文件](plugins/paddleocr/THIRD-PARTY-NOTICES.txt) 或运行 `st-paddleocr.exe --licenses`。

运行使用 CPU，无需另放模型或 onnxruntime.dll。当前 Windows x64 构建依赖系统 DirectML、DXCore 和 Microsoft Visual C++ 2015–2022 x64 运行库。若系统缺少必需的 DLL，PaddleOCR 无法启动，ST 可按设置回退到系统识别。

## 开源许可

本仓库的 ST 插件源代码、公共协议库和示例采用 [Apache License 2.0](LICENSE)。第三方依赖、模型及运行库各自遵循原有许可，详见 [PaddleOCR 第三方声明](plugins/paddleocr/THIRD-PARTY-NOTICES.txt)。
