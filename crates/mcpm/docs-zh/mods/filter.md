# Mod 列表筛选语法（Filter）

`mcpm-tools mods list` 与 `mcpm mods list` 共用 `-F` / `--filter <FILTER>` 筛选语法，在 TUI、Console 与 Raw 模式下表现一致；TUI 中的 Filter 卡片实时编辑同一表达式。

[English](../../docs/mods/filter.md)

## 基本语法

| 语法 | 含义 |
| --- | --- |
| `Fabric`、`'Fabric API'`、`"Fabric API"` | 不区分大小写的包含匹配。 |
| `=fabric`、`='Fabric API'` | 不区分大小写的完整值精确匹配。 |
| `~'^Fabric.*API$'` | Rust 正则表达式匹配（默认不区分大小写；模式必须加引号）。 |
| `@name`、`@modid`、`@version`、`@file`、`@status`、`@loaders` | 将紧随其后的值或括号组限定到指定字段。 |
| `A B`、`A & B` | 逻辑与（AND），优先级高于 OR。 |
| `A \| B` | 逻辑或（OR）。 |
| `(A \| B) & C` | 使用括号改变优先级或共享字段作用域。 |

## 字段作用域与匹配规则

- 未指定字段时，条件同时搜索 `name`、`modid`、`version`、`file`、`status` 与 `loaders`（包含折叠的嵌套声明），不搜索 `index`。
- `@loaders` 逐个匹配每个加载器名称（不含显示方括号）；`@file` 匹配按 `--path-style` 呈现的归档路径；`@status` 匹配 `enabled` 或 `disabled`。
- 字段限定只作用于紧随其后的单个值或括号组。括号内的条件继承外层字段，组内显式声明的新字段覆盖继承字段：

```text
@loaders (Forge | Fabric)
@loaders (=Forge | =Fabric)
@name (Fabric | @modid =sodium)
@status =disabled & @version ~'^1\.21'
```

- 在 `@loaders Forge | Fabric` 中，`@loaders` 仅作用于 `Forge`，`Fabric` 会搜索全部字段；如需同时限定，请写成 `@loaders (Forge | Fabric)`。
- 空表达式匹配所有行；`=""` 匹配空字段值。

## 转义与正则

- **引号外**：使用反斜杠转义 `@`、`(`、`)`、`&`、`|`、`=`、`~`、单引号、双引号、反斜杠与空格。包含空格的短语建议直接用引号包裹。
- **引号内**：仅转义与外层相同的引号和反斜杠，其余反斜杠保持原样（例如 `~'^\d+$'` 无需双重转义）。
- **正则限制**：正则默认子串匹配且不区分大小写，可使用 `^`/`$` 限定首尾、使用 `(?-i)` 开启区分大小写；不支持环视与反向引用。

```text
@file user\@host.jar
@name "He said \"hello\""
@modid ~'^\d+$'
```

## 示例

```sh
mcpm-tools mods list ./mods -F "@modid 'fabric'"
mcpm-tools mods list ./mods -F "@loaders (=forge | =fabric) & @status =enabled"
mcpm mods list --all -F "@version ~'^0\.6' | @name ='Sodium'"
mcpm --raw mods list -E -F "@name ~'API$'" -H
```

## 交互与边界行为

- 语法错误（未知字段、缺少值、非法正则、未闭合引号或括号）会报告出错的字符列号；CLI 模式下直接以非零退出，TUI 模式下实时标出错误位置且在恢复合法前不匹配任何行。
- 服务端命令的输入选择（`--file`、`--modid`、`--name`、`--all`）在筛选之前执行，Filter 仅在已选定的文件范围内生效。
- Console 与 Raw 会搜索全部声明（含隐藏嵌套子项）；未传 `-E` / `--expanded` 时，每个输入文件仅输出首个匹配声明。TUI 会自动展开通往匹配子项的祖先路径作为上下文。
