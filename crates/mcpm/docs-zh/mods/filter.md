# Mod 列表筛选语法（Filter）

`mcpm-tools mods list` 与 `mcpm mods list` 共用 `-F` / `--filter <FILTER>` 筛选语法，在 TUI、Console、TSV 与 JSON 模式下行为一致；TUI 中的 Filter 卡片实时编辑同一表达式。

[English](../../docs/mods/filter.md)

## 快速示例

```text
# 搜索包含 "fabric" 的任意字段
fabric

# 精确匹配加载器为 forge 或 fabric，且当前处于启用状态
@loaders (=forge | =fabric) & @status =enabled

# 按正则匹配版本号以 0.6 开头的 Mod，或名称精确等于 Sodium
@version ~'^0\.6' | @name ='Sodium'

# 查找名称包含 API 且未禁用的 Mod
@name 'API' @status =enabled
```

## 可用字段

使用 `@<字段名>` 将紧随其后的单个匹配值或括号组限定到指定字段（字段名大小写不敏感）：

| 字段 | 匹配目标 | 说明 |
| --- | --- | --- |
| `@name` | Mod 显示名称 | 未识别文件匹配去除后缀后的文件名 |
| `@modid` | Mod ID | 未识别或失败行视为空串 |
| `@version` | Mod 版本号 | 未识别或失败行视为空串 |
| `@file` | 归档路径 | 按当前 `--path-style` 格式化后的文件路径或嵌套归档链 |
| `@status` | 启用状态 | 取值为 `enabled`（`.jar`）或 `disabled`（`.jar.disabled`）；嵌套声明继承外层状态 |
| `@loaders` | 加载器名称 | 逐个匹配识别成功的加载器（如 `forge`、`neoforge`、`fabric`），不含显示方括号 |

省略字段限定时，条件同时搜索上述全部 6 个字段（包含折叠的嵌套声明），不搜索 `index` 序号列。

## 匹配运算符

每个条件由可选的匹配前缀与值组成：

| 运算符 | 形式 | 匹配规则 |
| --- | --- | --- |
| 包含（默认） | `VALUE`、`'VALUE'`、`"VALUE"` | 不区分大小写的子串包含匹配 |
| 精确匹配 | `=VALUE`、`='VALUE'`、`="VALUE"` | 不区分大小写的完整值精确匹配；`=""` 匹配空字段值 |
| 正则匹配 | `~'PATTERN'`、`~"PATTERN"` | Rust 正则表达式匹配，默认不区分大小写；模式必须用单引号或双引号包裹 |

## 逻辑组合与优先级

表达式支持逻辑与、逻辑或与括号分组（最大嵌套深度 `64`）：

| 语法 | 含义 | 优先级 |
| --- | --- | --- |
| `(...)` | 括号分组，控制求值顺序或共享字段作用域 | 最高 |
| `A B` 或 `A & B` | 逻辑与（AND）；相邻条件以空白或 `&` 分隔 | 中 |
| `A \| B` | 逻辑或（OR） | 最低 |

空表达式匹配所有行。

### 字段作用域规则

字段限定（`@field`）只作用于紧随其后的单个值或括号组。括号内的条件继承外层字段限定，组内声明的新字段会覆盖继承字段：

```text
# 两个加载器均限定在 @loaders 字段内
@loaders (forge | fabric)
@loaders (=forge | =fabric)

# 括号内前半部分匹配 @name，后半部分切换为精确匹配 @modid
@name (Fabric | @modid =sodium)

# 组合多个字段条件
@status =disabled & @version ~'^1\.21'
```

在 `@loaders forge | fabric` 中，`@loaders` 仅作用于 `forge`，右侧的 `fabric` 会搜索全部字段；如需两者均限定在加载器字段内，需写成 `@loaders (forge | fabric)`。

## 引号、转义与正则规则

- **引号外转义**：使用反斜杠 `\` 转义特殊字符（`@`、`(`、`)`、`&`、`\|`、`=`、`~`、`'`、`"`、`\` 与空格）。包含空格的短语建议直接用单引号或双引号包裹。
- **引号内转义**：仅转义与外层相同的引号和反斜杠 `\\`，其余反斜杠按原样保留（因此正则中的 `\d`、`\.` 无需双重转义）。
- **正则语法说明**：使用 Rust 正则引擎，默认不区分大小写且为子串匹配；可用 `^` / `$` 限定完整首尾，用 `(?-i)` 开启区分大小写；不支持环视与反向引用。

```text
# 引号外转义 @ 字符
@file user\@host.jar

# 双引号内转义双引号
@name "He said \"hello\""

# 单引号内直接书写正则字符类
@modid ~'^\d+$'

# 开启区分大小写的正则匹配
@name ~'(?-i)^Sodium$'
```

## 命令行示例

```sh
# 筛选 Mod ID 包含 fabric 的行
mcpm-tools mods list ./mods -F "@modid 'fabric'"

# 筛选启用中的 Forge 或 Fabric Mod
mcpm-tools mods list ./mods -F "@loaders (=forge | =fabric) & @status =enabled"

# 在服务端 Mod 列表中按正则筛选版本并展开嵌套声明，输出带表头 TSV
mcpm mods list -s ./server -E --tsv -H -F "@name ~'API$' & @status =enabled"

# 查找空版本号的未识别或失败记录
mcpm-tools mods list ./mods -E -F '@version =""' --console
```

## 语法错误与筛选范围

- **错误定位**：遇到未知字段名、缺少值、未加引号的正则、非法正则、未闭合引号或括号以及超过 64 层嵌套时，会报告基于 1 的字符列号。CLI 模式下直接以非零退出；TUI 模式下实时标出错误位置，恢复合法表达式后继续匹配。
- **选择顺序**：服务端 `mcpm mods list` 先按 `--file`、`--modid`、`--name` 或 `-a` 确定文件集合，再应用 `-F` 筛选。
- **折叠与嵌套行为**：Console、TSV 与 JSON 会搜索全部声明（含嵌套子项）；未传 `-E` / `--expanded` 时每个文件仅输出首个匹配声明。TUI 会自动展开通往匹配子项的祖先路径以便查看上下文。
