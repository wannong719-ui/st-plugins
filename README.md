# ST 插件

本仓库用于开发和分发 [ST 截图工具](https://github.com/wannong719-ui/st) 的 Windows x64 插件。`plugins/` 保存插件源码，`main` 分支根目录保存签名目录，安装包通过 [GitHub Releases](https://github.com/wannong719-ui/st-plugins/releases) 发布。

## 安装与使用

以普通用户身份启动 ST，打开「设置 → 扩展管理」。管理员模式下无法运行外部插件。

- **在线安装**：点击「刷新目录」，找到插件后点击「下载安装」。ST 只在手动刷新时请求插件目录。
- **离线安装**：点击「导入插件」，选择官方签名的 `.stplugin` 文件，无需解压。在线目录尚未发布时也可以使用此方式。

以二维码识别插件（`st.qrcode`）为例，安装并启用后，按 `F1` 框选二维码，点击截图工具栏中的二维码图标。若已取消固定，可从「更多扩展」中找到它。也可以在扩展管理的「管理」菜单中选择「从图片运行」。

插件会收到选区或所选图片，并以当前用户权限运行。签名用于验证来源和文件完整性，插件仍可访问当前用户有权访问的文件和网络。

## 本地调试

将 `st` 和 `st-plugins` 放在同一父目录，在 Windows x64 上安装 Rust MSVC 工具链、Visual Studio C++ 桌面开发工具和 Windows SDK。在本仓库根目录以普通用户身份运行 PowerShell 7.2 或更新版本。

| 命令 | 用途 |
| --- | --- |
| `.\Dev.ps1` | 编译二维码插件并启动 ST Dev。请先退出已运行的 ST Dev，Beta 和正式版可以继续运行 |
| `.\Dev.ps1 -NoHotkeys` | 启动 ST Dev，本次不注册全局快捷键。可从托盘截图或使用「选图运行」 |
| `.\Dev.ps1 -BuildOnly` | 仅重新编译二维码插件。可在另一个终端运行，下一次调用立即生效 |
| `.\Dev.ps1 -Test` | 生成测试二维码，验证 ST 能加载并调用插件，模拟同一路径下的 EXE 重新生成。无需退出 ST 或使用签名密钥 |

启动后在「扩展管理」中点击「选图运行」，或按 Ctrl+Shift+F1 框选二维码后点击工具栏图标。调试信息写入标准错误流即可在启动终端查看。要在算法中长时间停留，可在 IDE 里调试 `reads_generated_qr` 单元测试。

新增插件时，先自行编译 EXE，再在 [dev.toml](dev.toml) 添加一个 `[[plugins]]` 条目，指定唯一 ID、名称、描述、三段版本号和 EXE 相对路径，然后点击「重载配置」。路径以配置所在目录为基准，不能指向目录外。重载失败时保留上次成功载入的配置。修改 EXE 无需重载或递增版本号。

本地插件会以当前用户权限运行，**仅加载自己信任的程序**。只有 Debug 版 ST 显式指定 `--dev-plugins` 后才会读取这份配置。开发设置和历史记录使用独立的 `ST-Dev` 目录，签名目录、正式插件及其备份保持不变。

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

没有识别结果时返回 `{"text":""}`。执行失败时返回非零退出码。

### 安装包格式

`.stplugin` 是 ZIP 文件，根目录只能包含以下三个文件。

| 文件 | 内容 |
| --- | --- |
| `manifest.json` | 插件信息、版本、最低 ST 版本、平台、接口版本、动作和 EXE 的 SHA-256 |
| `signature.sig` | 对清单原始字节生成的 RSA-3072 签名，使用 PKCS#1 v1.5 和 SHA-256 |
| `plugin.exe` | 插件可执行文件 |

安装包和 EXE 各自不得超过 64 MiB，清单不得超过 8 KiB。ST 在安装和每次运行时校验 EXE。

## 维护与发布

签名打包和安装测试脚本位于[主项目的 plugin-kit](https://github.com/wannong719-ui/st/tree/main/plugin-kit)。下列 PowerShell 命令从本仓库根目录执行，假设 `st` 和 `st-plugins` 位于同一父目录。

### 本地校验

在 Windows 上使用 PowerShell 7.2 或更高版本运行以下命令。第一条验证本仓库的签名目录，第二条还会核对指定附件的名称、大小、SHA-256、清单签名和 EXE 摘要。校验过程无需私钥，也不会运行插件。

```powershell
.\Test-Catalog.ps1
.\Test-Catalog.ps1 -PackagePath ..\st\plugin-kit\out\qrcode-1.0.0.stplugin
```

默认公钥取自 `..\st\plugin-kit\publisher.blob`。主项目在其他位置时，可用 `-PublicKey` 指定对应的公钥文件。单独克隆本仓库时，需另行取得主程序使用的可信公钥。

### 1. 准备签名目录

首次发布且尚无目录时，可直接打包。若已有发布记录，先同步本仓库的 `main` 分支，确保 `..\st\plugin-kit\out\` 中的 `index.json` 和 `index.sig` 与最新发布的目录一致。打包脚本会验证原目录签名，替换同一 ID 的条目并保留其他插件。

### 2. 测试与打包

维护者需要 Windows x64、PowerShell 7.2 或更高版本、ST 的 Rust 构建环境，以及与宿主内嵌公钥匹配的签名密钥。只签署经过审核的程序。私钥应离线备份，禁止提交到仓库或上传到 Release。

以下命令测试插件安装、更新、回退和卸载流程，并打包二维码插件。若首次发布所需的文件已生成，直接使用同一批产物即可。

```powershell
..\st\plugin-kit\Test-Plugins.ps1
..\st\plugin-kit\Build-Plugin.ps1 -Version 1.0.0
```

测试脚本生成的临时包仅供本地验证。正式产物位于 `..\st\plugin-kit\out\`。发布其他插件时，用实际 EXE 路径和插件信息替换以下示例参数。

```powershell
..\st\plugin-kit\Build-Plugin.ps1 -Id st.example -Name '图片分析' -Description '分析所选图片并返回文字' -Version 1.0.0 -Executable .\example.exe
```

### 3. 发布安装包，再更新目录

ST 根据插件 ID 和版本号推导下载地址。以 `st.qrcode` 的 `1.0.0` 版本为例，去掉 ID 前缀 `st.` 后，发布信息如下。

| 项目 | 示例 |
| --- | --- |
| Release 标签 | `qrcode-v1.0.0` |
| Release 附件 | `qrcode-1.0.0.stplugin` |
| 仓库根目录文件 | `.gitattributes`、`index.json`、`index.sig` |

1. 确认公开仓库的 `main` 分支已有初始提交。首次提交可包含说明和校验脚本，等安装包可下载后再提交 `index.json` 和 `index.sig`。
2. 将同一批产物中的三个目录文件复制到本仓库根目录，按上面的「本地校验」步骤检查待发布附件。使用打包脚本输出的标签创建 Release，上传原始安装包并发布。更新时递增三段式版本号，保留旧版本附件。
3. 确认附件可下载后，将三个目录文件一起提交到 `main`。
4. 在 ST 中刷新目录，确认显示的版本正确，下载安装并用已知图片验证结果。

**请保留签名文件和目录的原始字节。** `index.json` 上限为 256 KiB。重新格式化、转换编码或改写换行都会导致验签失败。`.gitattributes` 用于防止 Git 自动转换换行。

如果刚发布后刷新失败，GitHub 可能仍在缓存旧版本的目录或签名。ST 会保留上次验证成功的缓存。稍后重试，若仍失败，请核对两个文件是否来自同一批打包产物。
