# 清单、入口与设置

[开发指南](README.md) · [JSON Schema](manifest.schema.json) · [完整示例](../../examples/image-to-image/manifest.json)

每个包一个操作。清单是 UTF-8 JSON 对象，无 BOM，禁止重复键和未定义字段。下表中字符数按 Unicode 标量值计，展示字段必须有可见内容且不含控制字符。发布者不能通过清单选择启动命令、设置官方标记或强制用户启用。

| 字段 | 要求 |
|---|---|
| api_version | 只接受整数 3。缺失、字符串、其他版本一律拒绝。插件自身版本 version 独立递增 |
| id | 两段小写标识，点号分隔。每段以字母开头，仅含小写字母、数字和短横线，1 至 32 字符。保留 st.* 给官方。ID 持久不变 |
| name / description / author | 必填，分别最多 24、100、48 字符。author 是展示名称 |
| version / min_st_version | 必填，均为三段非负十进制整数，每段符合 u64 范围。除 0 外无前导零，无 v 前缀、预发布或构建后缀 |
| platform | 固定为 windows-x86_64 |
| homepage | 可选，完整 HTTPS 地址，最多 2,048 字符，规则同链接结果 |
| icon | 可选，仅允许 icon.png。省略时使用宿主默认图标 |
| mode | once 或 interactive。session 为未启用的草案。第三方仅允许 once |
| input / output | 每个字段一个值。见下表。输出必须与成功结果一致 |
| entrypoints | 非空且不重复的入口数组，不能包含输入类型不支持的入口 |
| network | 必填布尔值。会联网的插件必须声明 true。宿主在执行前提醒用户本次交付什么数据 |
| permissions | 仅 interactive 必填，依次为 screen_capture、own_window、save_file |
| settings | 可选，省略时请求中的 settings 为 {} |
| executable_sha256 / icon_sha256 | 打包时写入的文件原始字节摘要，64 位小写十六进制。成品必须有程序摘要，有图标时必须且仅此时提供图标摘要 |

## 输入与入口

下表列出 API v3 定义的组合。开发本地扩展时，请先核对[当前可用的入口和结果](README.md#本地导入支持范围)。例如，协议定义了 `image → url`，当前 ST 导入本地包时会拒绝这个组合。

| 模式 | input | 允许的 entrypoints | output |
|---|---|---|---|
| once | image | screenshot、pin、history、image-file、hotkey | text、image、url、file、none |
| once | text | text-result | text、image、url、file、none |
| interactive | region | screenshot | file，插件负责保存，详见[交互会话](interactive.md) |

screenshot 在 interactive 下只取桌面物理坐标，单次模式下取框选图片，pin 取当前贴图，history 只取用户选中的一条截图，image-file 由宿主选图并转成 PNG。hotkey 由 ST 注册，用户设置按键后按下进入框选，不静默采集。text-result 由用户在结果页主动调用，仅传选中文字，未选中时须明确选择使用全文。

入口受启用状态和可用数据约束。多个入口共用同一份插件设置。排序、固定和快捷键保存在 ST，冲突时由用户选择。需求超出这个表时先扩展宿主协议，不能用插件 ID、显示名或图标触发额外权利。

## 配置字段

所有扩展共用 ST 的设置表单。插件按显示顺序声明字段，ST 负责布局、主题、键盘导航和本机加密保存。打开表单时无需启动插件。settings 包含 fields 数组，可选 note（最多 48 字符）。fields 最多 10 项，表单为 1 至 10 行。每项的 key 在插件内唯一，区分大小写，限 1 至 48 个 ASCII 字母、数字或下划线。label 最多 10 字符。kind 必填。可选 hint 最多 48 字符，section 最多 14 字符。第一项开启第一组，后续至多一项可用 section 开启第二组。

| kind | 值与默认值 |
|---|---|
| text | 单行文本，未指定默认值时为空字符串。开发版允许提供 `choices` 作为建议值，与 `fetch` 互斥，保留自由输入 |
| url | 合法 HTTPS 地址。仅 localhost 和 127.0.0.1 可使用 HTTP。无用户名或密码，端口范围 1 至 65535 |
| secret | 掩码显示，禁止 default，不回显到提示或日志 |
| choice | choices 为 1 至 256 个互不重复的非空选项，每项最多 160 字符。必须有 default 且等于其中一项 |
| toggle | 必须有 default，值和默认值均为字符串 "true" 或 "false" |
| file | 宿主打开单文件选择器。仅传用户明确选中的本地文件绝对路径，不允许插件声明默认路径。不得自动打开文件或将路径解释为命令 |

### 图片实时预览

本地导入或开发调试的离线 `image → image` 插件可以在需要临时编辑的字段上声明 `"preview":true`，见[图片翻转](../../examples/image-to-image/manifest.json)。至少声明一项时，ST 在用户主动使用插件后打开通用图片编辑器，按字段顺序显示侧栏。未声明时保留原有的结果预览和重新生成流程。

- 仅适用于 `mode=once`、`network=false`。支持 `text`、`choice`、`toggle`，可复用 `choices` 和 `show_when`。`secret`、`url`、`fetch` 和 `variation` 不参与实时编辑。
- 每次处理都使用原图和当前参数，插件应避免写文件等副作用。只有最新结果可以复制、保存和贴图。更改参数不会修改默认设置，点击「设为默认」只保存当前可见的预览字段，保留其他已保存值。
- 水印的自动添加开关只在扩展设置中修改。提取原图水印为官方水印插件专用操作。

### 选项与校验

新版 ST Dev 支持给 `choice` 添加可选的 `display` 和 `show_when`。省略时沿用常显的下拉菜单。旧版宿主会拒绝未知字段，发布前需确认宿主支持。

| display | 限制 |
|---|---|
| `"menu"` | 下拉菜单 |
| `"buttons"` | 2 至 6 个按钮。每项最多 10 字，且最长项字数乘选项数不超过 30 |
| `{"colors":["ffffff","000000"]}` | 2 至 6 个色块。每项最多 3 字，按选项顺序提供六位十六进制 RGB |
| `{"dots":[[7],[0,7,14]]}` | 2 至 10 个点位示意图。每项最多 4 字，对应 1 至 15 个点。5 列 3 行，从左上角按行编号 0 至 14。9 项按声明顺序显示为九宫格，其他超过 5 项的占两行 |

所有插件可将至多三个连续 `toggle` 设为 `"display":"inline"`，同一行显示。标签最多 7 字，不能带 `section` 或 `show_when`，每个表单只允许一组。

例如 `"show_when":{"field":"position","equals":"平铺"}` 让间距仅在选中平铺时出现。`choice` 或 `text` 可引用前面 `choice` 的有效选项或 `toggle` 的字符串值。父项隐藏时其子项一起隐藏。条件字段不能开启分组。整个表单最多 10 行，包含隐藏项。隐藏项保留原值并传入插件，仍须符合字段类型和协议长度限制。插件按当前模式读取适用的参数。

开发版提供以下可选校验规则。省略这些属性时按原有字段类型校验。

- `settings.require_one` 可以列出 2 至 10 个不同的开关键名，保存时至少要打开其中一项。
- 可见 `text` 可用 `max_length` 限制字符数（1 至 4096），也可用 `integer_range` 指定有符号 32 位整数范围，包含上下界。默认值和建议值同样受限制。若非数字默认值也在 `choices` 中，可作为特殊选项使用，例如 `"default":"自动","choices":["自动","12","24"],"integer_range":[8,256]`。两种规则均不能配合 `fetch`。
- `required` 和上述文本限制只在该字段可见时生效。`integer_range` 允许留空，如需禁止留空，同时声明 `"required":true`。

required 是布尔值，默认 false。各项值均为字符串，禁止控制字符。default 最多 512 字符，运行值最多 4,096 字符。单项必填且值为空或格式无效时，ST 在启动前提示修正。可选项没有值时传空字符串。隐藏密钥也必须由用户输入。file 路径失效时重新选择。配置对象按紧凑 UTF-8 JSON 编码最多 32 KiB，同时受整个请求头上限约束。

请求只传当前插件已声明的键，逐一填入保存值或默认值。新版本移除字段后不再发送，类型改变或值失效时重新确认。配置页直接读取清单。禁止启动旧命令查询字段、测试连接或获取选项。需要主动联网的设置操作见[官方插件迁移](migration.md)。

```json
{
  "fields": [
    {"key":"axis","label":"翻转方向","kind":"choice","choices":["水平","垂直"],"default":"水平"},
    {"key":"keep_alpha","label":"保留透明度","kind":"toggle","default":"true"}
  ]
}
```

宿主将上述设置转换为请求中的值对象。

```json
{"axis":"水平","keep_alpha":"true"}
```

Schema 检查结构。校验程序另需检查字段键唯一、分组、默认值属于选项、URL 合法性、字节限制、来源、实际文件与摘要。

## 官方签名清单

`st.*` 可使用 `category`（`extension` 或 `ocr`）、`builtin_icon`（`extension`、`ocr`、`qrcode`、`textpick` 或 `translate`）和布尔值 `default_enabled`。官方翻译的 `settings.test` 和文本字段的 `fetch` 为布尔值，分别允许手动测试和获取选项。第三方示例不得使用这些字段。发布脚本从插件项目的 `settings.json` 读取声明并写入清单，整个清单上限为 8 KiB。

### 图片预览中的「换一组」（开发版）

官方 `image → image` 单次插件可在 `settings` 中声明 `"variation": {"field":"layout","equals":"随机组合"}`。`field` 必须指向一个始终可见的 `choice`，`equals` 必须是该字段的选项。声明后禁止使用 `st_variation` 作为表单字段。

仅当当前选项匹配时，ST 在请求的 `settings` 内额外传递 `st_variation`，值为无符号 32 位整数的十进制字符串。初始为 `"0"`。预览中点击「换一组」时加一，「重新生成」保持当前组号。每次使用原始图片，组号只跟随本次预览，不写入用户配置。
