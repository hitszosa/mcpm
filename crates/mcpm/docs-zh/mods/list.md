# `mcpm-tools mods list`

浏览或列出指定文件与目录中的 Minecraft Mod 声明、版本号、启用状态与加载器信息。支持交互式 TUI、格式化 Console 列表与适合脚本解析的 Raw TSV 输出。

[English](../../docs/mods/list.md)

## 命令形式

```text
mcpm-tools mods list [OPTIONS] [PATH]...
```

## 参数与选项

### 参数

| 参数 | 说明 |
| --- | --- |
| `[PATH]...` | Mod 文件（`.jar` / `.jar.disabled`）或目录，可混合传入多个；重定向 stdin 每行追加一个路径。省略时默认扫描当前目录 `.`。 |

### 模式与加载选项

| 选项 | 说明 |
| --- | --- |
| `-N`, `--no-ui` | 禁用 TUI，输出格式化 Console 列表。 |
| `-p`, `--parallelism <COUNT>` | 并发读取与识别外层归档的最大数量，默认 `10`；设为 `1` 时顺序处理。 |
| `-P`, `--identify-parallelism <COUNT>` | 仅 TUI 生效：并发向远程来源识别外层归档的最大请求数，默认 `10`。 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 仅 TUI 生效：选择用于后台识别的远程来源（如 `modrinth`、`curseforge`）；显式指定覆盖默认配置。 |
| `--no-cache` | 禁用只读缓存查询，直接解析文件。 |
| `--cache-dir <PATH>` | 指定已初始化的缓存目录，替代默认 `~/.mcpm/cache/mods`；与 `--no-cache` 互斥。 |

### 筛选与样式选项

| 选项 | 说明 |
| --- | --- |
| `-F`, `--filter <FILTER>` | 按表达式筛选显示行，并作为 TUI Filter 卡片的初始条件；详见 [Filter 语法](filter.md)。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`）。 |
| `-E`, `--expanded` | 在 TUI 中默认展开全部分支；在 Console 与 Raw 中列出所有声明与嵌套 Mod（Console 同时列出被加载器筛选忽略的文件名）。 |
| `--index-type <TYPE>` | 控制 Console / TUI 的编号排版：`flat`（默认，完整编号）或 `tree`（对齐首项并缩进嵌套层级）。Raw 模式忽略视觉缩进。 |
| `-C <INMVFSL>` | 按单字母选择显示列：`I`=index、`N`=name、`M`=modid、`V`=version、`F`=filename、`S`=status、`L`=loaders。 |
| `--columns <COLUMNS>` | 逗号分隔的列名列表，与 `-C`、`--column` 取并集。 |
| `--column <COLUMN>` | 选择单个列，可重复指定。 |
| `-H`, `--headers` | 在 Raw TSV 模式下首行输出列名表头；Console 与 TUI 忽略此选项。 |
| `--path-style <STYLE>` | 控制嵌套归档路径格式：`full`（默认）、`inner` 或 `outer`。 |
| `--width <WIDTH>` | 覆盖 Console 排版宽度（`1`–`65535`）；TUI 与 Raw 忽略此选项。 |

## 示例

```sh
# 在当前目录打开交互式 TUI
mcpm-tools mods list

# 以 Console 列表查看指定目录（包含启用/禁用状态列）
mcpm-tools mods list ./mods -N -C INMVFSL

# 以展开模式筛选所有已禁用的 Fabric Mod，并输出带表头的 Raw TSV
mcpm-tools mods list ./mods --raw -H -E -F "@status =disabled & @loaders =fabric"

# 通过 SSH 在远端主机列出 Mod
mcpm-tools --ssh 'ssh user@host' mods list /srv/minecraft/mods -N -p 4
```

## 列定义

默认展示 6 列：`index`、`name`、`modid`、`version`、`filename`、`loaders`。如需查看文件启用状态，可通过 `-C`、`--columns` 或 `--column` 选入 `status`。显式选列时始终按 `I, N, M, V, F, S, L` 固定顺序输出。

| 字母 | 列名（Raw 表头） | 含义 |
| --- | --- | --- |
| `I` | `index` | 文件、加载器、多声明与嵌套层级的序号。 |
| `N` | `name` | Mod 显示名称；未识别文件回退为去除后缀的文件名。 |
| `M` | `modid` | Mod ID；未识别或失败行为空。 |
| `V` | `version` | Mod 版本号；未识别或失败行为空。 |
| `F` | `filename` | 外层文件名或按 `--path-style` 格式化的嵌套归档链。 |
| `S` | `status` | 启用状态：`enabled`（`.jar`）或 `disabled`（`.jar.disabled`）；嵌套声明继承外层归档状态。 |
| `L` | `loaders` | 识别成功的加载器信息。 |

## 输出模式

### TUI 模式（终端默认）

上方显示可滚动的 Mod 树，下方显示紧凑的 Details 卡片。TUI 会在后台按列表顺序向已配置的远程来源识别外层归档，并可直接在 Details 中按 `Enter` 查看对应远程项目的发布文件列表。

- **导航与展开**：`Up`/`Down`、`PageUp`/`PageDown`、`Home`/`End` 移动选中项；`Left`/`Right` 或 `Space` 展开或折叠当前层级；`e` 展开全部。
- **筛选与详情**：`F` 打开或聚焦 Filter 卡片（`Esc` 或大写 `Q` 关闭并保留条件，`r` 重置筛选）；`Tab`/`Shift-Tab` 切换卡片；`c` 复制 Details 中当前选中字段的完整文本；`Enter` 打开已匹配来源的发布文件列表或切换全屏详情；`i` 查看被忽略的文件；`q`/`Esc` 退出。

### Console 模式（`-N` / `--no-ui`）

按终端宽度自适应表格或堆叠字段组排版，不发起远程来源识别。默认视图每个文件仅显示首个识别声明并附带其余声明计数；传入 `-E` / `--expanded` 展开全部声明与失败记录。末尾展示被加载器过滤的文件数以及只读缓存命中摘要。

### Raw 模式（`--raw` 或 stdout 重定向）

输出纯净、无样式、无交互的 TSV，字段内的制表符、换行符与反斜杠均按反斜杠规则转义：

- **无视觉装饰**：不注入 `--index-type tree` 的树缩进空格或引导符；`index` 始终为纯规范序号（例如 `1`、`1-fabric+1`）。
- **纯净字段值**：`loaders` 严格输出小写逗号分隔的加载器 ID（如 `fabric` 或 `forge,neoforge`），未识别或失败行置空，绝不混入 `[Fabric]`、`(+2 mods)` 或 `[unrecognized]` 等提示文本；`status` 严格输出 `enabled` 或 `disabled`。
- **表头与统计**：默认无表头，传入 `-H` / `--headers` 时在首行输出选定列的小写表头。Raw 模式不输出忽略文件提示或缓存命中汇总行。

## 目录扫描与错误处理

- 目录仅非递归枚举直接包含的 `.jar` 与 `.jar.disabled` 文件并按路径排序，支持跟随指向普通文件与目录的符号链接。
- 单个路径无效、不可读或加载器解析失败时，错误写入 stderr 并继续处理其余输入；只要发生任何输入或识别失败，命令以非零状态退出。

## 共用行为

Loader 选择、路径样式、缓存选项与 SSH 执行规则见 [Mod 命令族概览](README.md#共用行为)。
