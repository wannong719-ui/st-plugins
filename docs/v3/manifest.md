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
| mode | once 或 session。第三方仅允许 once |
| input / output | 每个字段一个值。见下表。输出必须与成功结果一致 |
| entrypoints | 非空且不重复的入口数组，不能包含输入类型不支持的入口 |
| network | 必填布尔值。会联网的插件必须声明 true。宿主在执行前提醒用户本次交付什么数据 |
| settings | 可选，省略时请求中的 settings 为 {} |
| executable_sha256 / icon_sha256 | 打包时写入的文件原始字节摘要，64 位小写十六进制。成品必须有程序摘要，有图标时必须且仅此时提供图标摘要 |

## 输入与入口

| 模式 | input | 允许的 entrypoints | output |
|---|---|---|---|
| once | image | screenshot、pin、history、image-file、hotkey | text、image、url、file、none |
| once | text | text-result | text、image、url、file、none |
| session | frames | screenshot、hotkey | image、file，见[会话扩展](sessions.md) |

screenshot 取框选图片，pin 取当前贴图，history 只取用户选中的一条截图，image-file 由宿主选图并转成 PNG。hotkey 由 ST 注册，用户设置按键后按下进入框选，不静默采集。text-result 由用户在结果页主动调用，仅传选中文字，未选中时须明确选择使用全文。

入口受启用状态和可用数据约束。多个入口共用同一份插件设置。排序、固定和快捷键保存在 ST，冲突时由用户选择。需求超出这个表时先扩展宿主协议，不能用插件 ID、显示名或图标触发额外权利。

## 配置字段

settings 包含 fields 数组，可选 note（最多 48 字符）。fields 为 1 至 9 项。每项的 key 在插件内唯一，区分大小写，限 1 至 48 个 ASCII 字母、数字或下划线。label 最多 10 字符。kind 必填。可选 hint 最多 48 字符，section 最多 14 字符。第一项开启第一组，后续至多一项可用 section 开启第二组。

| kind | 值与默认值 |
|---|---|
| text | 单行文本，未指定默认值时为空字符串 |
| url | 合法 HTTPS 地址。仅 localhost 和 127.0.0.1 可使用 HTTP。无用户名或密码，端口范围 1 至 65535 |
| secret | 掩码显示，禁止 default，不回显到提示或日志 |
| choice | choices 为 1 至 256 个互不重复的非空选项，每项最多 160 字符。必须有 default 且等于其中一项 |
| toggle | 必须有 default，值和默认值均为字符串 "true" 或 "false" |
| file | 宿主打开单文件选择器。仅传用户明确选中的本地文件绝对路径，不允许插件声明默认路径。不得自动打开文件或将路径解释为命令 |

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
