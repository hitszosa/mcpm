> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# 自定义配色

`mcpm-tools customize` 默认打开 TUI，同时支持 `console`、`tsv` 与 `json` 模式执行查询与修改。配置目录为 `~/.mcpm/frontend/theme`，缺失项使用构建时嵌入的默认值。

顶部直接列出四个设置项：TUI Dark、TUI Light、Console Dark、Console Light，分别选择各自的配色方案。运行时自动检测终端背景，自动使用对应深浅配色；检测不可用时使用深色。←/→ 即时预览，Enter 应用并保存；`n` 输入不可变的 ID，复制所选类别的当前方案；Name 初始与 ID 相同，随后可编辑。`r` 只修改 Name，`d` 输入 `DELETE` 确认删除。内置方案不能删除。`e` 进入 Editing ID 页面，提供 Name、Types 复选框、Primary、Secondary 四项；选中 Name 即可行内编辑，支持 ←/→、Home/End、Backspace 和 Delete；此时快捷键字母作为文本输入，Ctrl-C 请求退出。Space 切换 Types 复选框，任意设置行的 Enter 都保存全部修改。Types 决定下方展示 TUI、Console 或两种预览，颜色使用 TUI 名称并以实际颜色显示，↑/↓ 选择设置。Esc 撤销未保存的修改或取消输入，`q` / `Ctrl-C` 请求退出。有未保存修改时，状态栏提示 `Y` 保存并退出、`N` 放弃并退出、`Esc` 继续编辑。状态栏以绿色显示保存文件路径、黄色显示警告、红色显示错误；`NO_COLOR` 下关闭颜色。

所有设置显示英文名称，命令的 `get`/`set` 也接受这些名称（大小写不敏感）。原有属性路径兼容使用。

```sh
mcpm-tools customize
mcpm-tools customize --console
mcpm-tools customize list --tsv -H
mcpm-tools customize list --tsv -H --columns key,value,label,display
mcpm-tools customize list --json
mcpm-tools customize --theme tui-dark scheme list --tsv -H
mcpm-tools customize --theme tui-dark scheme list --tsv -H --columns id,name,active,bundled,types,primary,secondary
mcpm-tools customize --theme tui-dark scheme create ocean --name Ocean --json
mcpm-tools customize --theme tui-dark scheme use ocean
mcpm-tools customize scheme rename ocean "Ocean Blue"
mcpm-tools customize scheme delete ocean
mcpm-tools customize set "TUI Dark Primary Color" Cyan
mcpm-tools customize get "Console Dark Primary Color" --json
```

## 预览与样式文件

预览区左上、右上分别展示 TUI Dark、TUI Light 的示例卡片；左下、右下分别展示 Console Dark、Console Light 的模拟输出。窄屏改为上下排列，高度不足时展示可见部分并提示拉高终端。预览保持终端背景，不强制填充深浅背景；仅与当前终端模式不匹配的预览提示切换 dark/light 模式；无法检测时保留提示。Console 预览使用 Dim 边框，并与上方留空行。配置中没有 appearance 设置。

启动时扫描 `CONFIG_DIR/styles` 下全部 `.toml` 样式集合，每个文件包含 `[[style]]` 数组。文件损坏或某条样式无效，仅记录 warning 并跳过，其他样式继续加载。已选方案不可用时回退到对应内置方案。`--log-level off` 可关闭 stderr warning，文件日志仍会记录。文件顺序固定，普通集合重复 ID 的后续定义跳过，`custom.toml` 的覆盖项优先。

```toml
[[style]]
version = 1
id = "ocean"
name = "Ocean"
types = ["tui"]
primary = "Cyan"
secondary = "Blue"
```

样式按 ID 覆盖内置默认项，支持局部覆盖。面板新建和编辑的方案统一保存到 `styles/custom.toml`，该文件最后加载并按 ID 覆盖原样式，其他集合文件不被改写。删除导入方案时，其 ID 记录在 `styles/custom.toml` 顶层的 `deleted` 数组中，重启后仍不加载；重新创建同一 ID 会清除此记录。设置保存在 `settings.toml`，加载器与代理端颜色保存在 `loader_colors.toml`（在 `[loader_colors.console]` 与 `[loader_colors.tui]` 中定义各 Mod 加载器、插件核心及 `velocity` 配色，其中 `velocity` 默认在 Console 下为 `cyan`、在 TUI 下为 `Cyan`）。各文件原子替换；重新序列化会移除所编辑文件的注释和原排版。

Console 颜色接受 `black`、`red`、`green`、`yellow`、`blue`、`magenta`、`cyan`、`white`，对应 `bright_` 形式，以及 `default_color`。TUI 接受 crossterm 的 `Black`、`DarkRed`、`DarkGreen`、`DarkYellow`、`DarkBlue`、`DarkMagenta`、`DarkCyan`、`Grey`、`DarkGrey`、`Red`、`Green`、`Yellow`、`Blue`、`Magenta`、`Cyan`、`White`、`Reset`；首字母大写严格使用 TUI 命名，小写严格使用 Console 命名，例如 `Red` 与 `red` 表示不同亮度。设置界面统一显示 TUI 名称。`mcpm-tools debug palette` 可预览调色板。

ID 仅允许英文字母、数字、下划线和连字符，必须唯一且创建后不可修改；Name 是可修改的显示名称。命令 `scheme create ID --name NAME` 可一次设置两者。

## 输出模式

全局 `Output options` 与模式优先级链见 [README](../README.md)。请求当前子命令不支持的输出模式（例如在子命令上显式传入 `--tui`、在非终端或 `TERM=dumb` 环境下显式传入 `--tui`，或对 `get`、`set`、`scheme use|create|rename|delete` 传入 `--tsv`）会立即报错并以退出码 `2` 退出。

| 命令 | 支持模式 | 终端默认（TTY） | 重定向默认（非 TTY） | 受 `cli.toml` `non_tty_format` 影响 | JSON 顶层形态 |
| --- | --- | --- | --- | --- | --- |
| `customize`（无子命令） | `tui`, `console`, `tsv`, `json` | `tui` | `tsv` | 是 | Array |
| `customize list` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Array |
| `customize scheme list` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Array |
| `customize get` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `customize set` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `customize scheme use\|create\|rename\|delete` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |

### TUI 与 Console

- **TUI**（仅无子命令 `customize` 支持）：交互式管理配色方案与实时预览，绘制于 `stderr`；`NO_COLOR` 禁用颜色但保留编辑能力。当 `stderr` 非终端或 `TERM=dumb` 时，无子命令默认自动退化为 `console`（等价于 `customize list`）；显式传入 `--tui` 不会降级，直接以退出码 `2` 报错。
- **Console**（TTY 下为 `Interactive`，非 TTY 下为无 ANSI 的 `Plain`）：
  - `customize` / `customize list`：`Interactive` 按 `Themes`、`Active Scheme Colors`、`Loader Colors` 分组并着色展示；`Plain` 输出 `<key> = <value>`（展示名与持久化值不同时附 `(<display>)`）。
  - `customize get`：`Interactive` 输出 `<label> (<key>) = <display>`（与持久化值不同时附 `[<value>]`）；`Plain` 输出四行 `key` / `label` / `value` / `display` 键值块。
  - `customize set`：`Interactive` 输出单行确认（`Updated ...: <prev> -> <new>` 或 `Set ... = <new>`）；`Plain` 输出 `updated <key>: <prev> -> <new>` 或 `set <key> = <new>`。
  - `customize scheme list`：`Interactive` 以 `*` 标记当前激活方案并展示色彩预览、`[bundled]`/`[custom]` 与 `types`；`Plain` 输出 `* <id>  <name>  bundled=<bool>  types=<types>  primary=<color>  secondary=<color>`。
  - `customize scheme use|create|rename|delete`：输出单行动作确认（不再倾倒全量方案列表）。

### TSV

仅无子命令 `customize`、`customize list` 与 `customize scheme list` 支持 TSV，并在 `Output options` 下提供 `-H`/`--headers`、`--columns` 与 `--column`。开启 `-H`/`--headers` 时先输出表头行。字段内的 `\`、`\t`、`\n`、`\r` 统一反斜杠转义，保证单行固定列数。

- **`customize` 与 `customize list`**（2 默认 / 4 可选）：
  - 默认列顺序：`key`、`value`
  - 全部可选列（规范顺序与 `-H` 表头名）：`key`、`value`、`label`、`display`
  - `value` 恒为可回填给 `customize set` 的规范持久化值（`theme.*` 为 scheme ID，颜色项为规范色名）；`display` 为人类可读的展示名。
- **`customize scheme list`**（3 默认 / 7 可选）：
  - 默认列顺序：`id`、`name`、`active`
  - 全部可选列（规范顺序与 `-H` 表头名）：`id`、`name`、`active`、`bundled`、`types`、`primary`、`secondary`
  - `active` 与 `bundled` 取 `true` / `false`；`types` 以逗号拼接（如 `tui,console`）；`primary` 与 `secondary` 为规范 TUI 色名。

### JSON

- **`customize`（非 TUI）与 `customize list`**：顶层为 JSON **Array**；**`customize get`**：顶层为 JSON **Object**（同 4 个字段，不含 `previous_value`）；**`customize set`**：顶层为 JSON **Object**，额外包含 `previous_value`（`string | null`，写入之前不存在的键时为 `null`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `key` | `string` | 持久化键名（例如 `theme.tui_dark`）。 |
| `label` | `string` | 英文展示标签（例如 `TUI Dark`）。 |
| `value` | `string` | 规范持久化值（例如 `default_dark` 或 `Cyan`）。 |
| `display` | `string` | 人类展示名（例如 `Default Dark` 或 `Cyan`）。 |
| `previous_value` | `string \| null` | （仅 `set`）更新前的持久化值；此前未设置时为 `null`。 |

```json
{"key":"styles.default_dark.primary","label":"Console Dark Primary Color","value":"Cyan","display":"Cyan","previous_value":"Blue"}
```

- **`customize scheme list`**：顶层为 JSON **Array**（`selection_bg` 缺失时为 `null`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | `string` | 方案标识符。 |
| `name` | `string` | 方案展示名称。 |
| `theme` | `string` | 查询的主题槽位（`console-dark`、`console-light`、`tui-dark` 或 `tui-light`）。 |
| `active` | `boolean` | 该方案在所查槽位是否为当前激活方案。 |
| `bundled` | `boolean` | 是否为内置方案。 |
| `types` | `string[]` | 适用目标列表（`tui`、`console`）。 |
| `primary` | `string` | 规范 TUI 主色名。 |
| `secondary` | `string` | 规范 TUI 辅色名。 |
| `selection_bg` | `string \| null` | 十六进制背景色（如 `"#303030"`）或 `null`。 |

```json
[{"id":"default_dark","name":"Default Dark","theme":"console-dark","active":true,"bundled":true,"types":["tui","console"],"primary":"Cyan","secondary":"Blue","selection_bg":"#303030"}]
```

- **`customize scheme use | create | rename | delete`**：顶层为按 `action` 区分的 JSON **Object**（不含全量 `schemes` 数组）：
  - `use`：`action`（`"use"`）、`theme`、`key`、`id`、`name`、`previous_id`
  - `create`：`action`（`"create"`）、`theme`、`key`、`id`、`name`、`cloned_from`、`active`（`boolean`）、`types`（`string[]`）、`primary`、`secondary`
  - `rename`：`action`（`"rename"`）、`id`、`name`、`previous_name`
  - `delete`：`action`（`"delete"`）、`id`、`name`、`reset_themes`（`string[]`，未触发槽位回退时为 `[]`）

```json
{"action":"use","theme":"console-dark","key":"theme.console_dark","id":"ocean","name":"Ocean","previous_id":"default_dark"}
```
