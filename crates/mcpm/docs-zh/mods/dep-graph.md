# Mod 依赖图

从 Mod 目录构建依赖图、以树形视图实时浏览或离线分析依赖关系，以及统计已保存依赖图快照的结构信息。针对已登记服务端的依赖图命令，参见[服务端 Mod 管理](../server/mods.md#mcpm-mods-dep-graph)。

[English](../../docs/mods/dep-graph.md)

## `mcpm-tools mods dep-graph build`

扫描指定目录中的 Mod 文件，构建依赖图并导出为 JSON。适合将结果保存为快照以供后续重复查询、离线分析或通过管道传给 `view` 与 `stats`。

```text
mcpm-tools mods dep-graph build [OPTIONS] [DIR]
```

### 参数

| 参数 | 说明 |
| --- | --- |
| `[DIR]` | 包含 Mod 文件的目录，默认 `.`。仅扫描顶层目录，不递归进入子目录。 |

### 选项

| 选项 | 说明 |
| --- | --- |
| `-o`, `--output <FILE>` | 将图 JSON 写入本地文件，已有文件会被覆盖。省略时写入 stdout。 |
| `-l`, `--loader <LOADER>` | 指定要识别的 Loader（`forge`、`neoforge`、`fabric`），可重复或用逗号分隔。 |
| `-L`, `--loaders <LOADERS>` | 以逗号分隔的 Loader 列表，与 `--loader` 合并生效。 |
| `--no-cache` | 禁用默认的只读 Mod 缓存，直接解析文件。与 `--cache-dir` 互斥。 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录替代目标主机上的 `~/.mcpm/cache/mods`。 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量，须为正整数。 |
| `--external <LOADER:MODID[:VERSION]>` | 添加外部运行组件，可重复指定；省略版本时仅按标识匹配。 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入构图；默认仅扫描启用的 `.jar` 文件。 |
| `--ssh <COMMAND>` / `--ssh-mcpmd <PATH>` | 在远端主机上扫描并构建依赖图，将 JSON 导出至本机。 |

### 示例

```sh
mcpm-tools mods dep-graph build ./mods -o graph.json
mcpm-tools mods dep-graph build ./mods -l fabric --external fabric:minecraft:1.21.1 -o graph.json
mcpm-tools mods dep-graph build ./mods --include-disabled -p 4 | mcpm-tools mods dep-graph view --problem
mcpm-tools --raw mods dep-graph build ./mods
```

### 交互终端防刷屏保护

当省略 `-o` / `--output` 且 stdout 为交互式终端（未重定向且未传入 `--raw`）时，命令会在扫描 Mod 前立即停止并报错，提示改用 `-o <FILE>`、重定向管道或 `--raw`，避免大体积 JSON 直接刷屏。

### 导出行为

- 默认仅扫描启用的 `.jar` 文件，并递归识别各 Loader 声明的内嵌 JAR。
- 单个 Mod 识别失败时记录到快照的 `identification_failures` 并在 stderr 报告诊断，其余成功记录仍正常导出。
- 导出的 JSON 记录声明关系、候选版本与识别失败列表，本身不更改 Mod 文件。

---

## `mcpm-tools mods dep-graph view`

以彩色树形结构查看 Mod 的正向依赖或反向被依赖关系。默认直接对目标目录实时构图并展示；也支持通过 `-i` 或管道读取已保存的图 JSON。

```text
mcpm-tools mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### 参数

| 参数 | 说明 |
| --- | --- |
| `[LOADER:MODID]...` | 指定根节点（如 `fabric:sodium`），可传多个；省略时展示图中全部有候选的节点，按 Loader 与 Mod ID 排序。 |

### 输入与实时构图选项

| 选项 | 说明 |
| --- | --- |
| `-i`, `--from-file <FILE>` | 离线读取本地保存的图 JSON（别名 `--input`）；传入 `-` 时从 stdin 读取。与 `--ssh` 及下列实时选项互斥。 |
| `-d`, `--directory <DIR>` | 实时模式下扫描的 Mod 目录，默认 `.`。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 实时模式下限制识别的 Loader。 |
| `--no-cache` / `--cache-dir <PATH>` | 实时模式下的只读缓存控制。 |
| `--include-disabled` | 实时模式下包含 `.jar.disabled` 文件。 |
| `--external <LOADER:MODID[:VERSION]>` | 实时模式下添加外部运行组件，可重复指定。 |
| `--parallelism <COUNT>` | 实时模式下并发识别的最大数量。仅提供长选项（`-p` 保留给 `--problem`）。 |

### 视图与筛选选项

| 选项 | 说明 |
| --- | --- |
| `-R`, `--reverse` | 反向模式：沿入边展示哪些 Mod 直接或间接依赖目标节点。 |
| `-S`, `--ignore-isolated-root` | 隐藏没有可展示子节点的孤立根（别名 `--iir`）；已选中的重复顶层 Mod 问题除外。 |
| `-g`, `--ignore <MOD>` | 忽略指定相邻 Mod（`loader:id`、`:id` 或 `id`），可重复指定。 |
| `-G`, `--ignores <MODS>` | 以逗号分隔的忽略列表，与 `--ignore` 合并生效。 |
| `-X`, `--no-default-ignores` | 关闭默认的 `minecraft` 忽略项；显式忽略项仍生效。 |
| `-t`, `--type <TYPE>` | 选择要展示的关系类别（`required`、`optional`、`recommended`、`suggested`、`breaks`/`break`、`conflicts`/`conflict`），可重复指定；指定后替换默认集合。 |
| `-T`, `--types <TYPES>` | 以逗号分隔的关系类别列表，与 `--type` 合并生效。 |
| `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | 按匹配结果筛选指定类别的边（`matched`、`unmatched`、`unknown` 或 `all`）。同一类别以最后一条规则为准，可覆盖 `--problem`。 |
| `-p`, `--problem` | 仅展示依赖/冲突问题与重复顶层 Mod；自动关闭默认 `minecraft` 忽略并隐藏无关孤立根。 |
| `--duplicate-primary` | 仅选择重复顶层 Mod 及其上下文路径；与 `--rule` 结果取并集。与 `--no-duplicate-primary` 互斥。 |
| `--no-duplicate-primary` | 关闭重复顶层 Mod 筛选（可覆盖 `--problem` 的默认启用），已可见节点上的重复标记仍保留。 |

### 示例

```sh
# 实时查看当前目录问题树
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p

# 实时查看指定 Mod 的反向被依赖树
mcpm-tools mods dep-graph view -d ./mods fabric:fabric-api -R

# 离线查看已保存的图快照
mcpm-tools mods dep-graph view -i graph.json --types required,optional,breaks,conflicts

# 通过管道衔接 build 与 view
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph view --problem
```

### 实时模式与离线模式切换

- 显式传入 `-i` / `--from-file`（或别名 `--input`）时，强制走本地离线模式；传入 `-` 时从 stdin 读取。此时不能同时指定 `--ssh`、`-d`、`-l`、`-L`、`--no-cache`、`--cache-dir`、`--include-disabled`、`--external` 或 `--parallelism`。
- 未传入 `-i`，且未显式传入任何实时选项与 `--ssh`，同时 stdin 非终端且包含非空数据时，自动从 stdin 读取图 JSON 并走离线模式，以兼容管道写法。
- 其他情况均走实时模式，在目标主机直接构图并仅返回筛选后的依赖树。

### 树形展示规则

- **默认范围**：未传 `-t`/`-T` 时仅展示 `required`、`breaks`、`conflicts`，并默认忽略 `minecraft`。显式查询的根节点始终保留。
- **正向折叠**：同一节点在最浅依赖层级展开，其余较深位置标记 `[shared]` 并折叠；指向当前祖先的边标记 `[cycle]` 并停止递归。
- **反向视图（`-R`）**：沿入边完整展开可见路径，不折叠共享节点，仅在遇到循环时标记 `[cycle]`。边标签中的 `parent:` 表示该来源 Mod 对父节点的约束。
- **候选标记**：`[no candidate]` 表示图中无候选；多候选节点展开展示各自的版本及来源（顶层、内嵌或外部）；同一 `(loader, modid)` 存在多个顶层 Mod 时标注 `[duplicate primary: N]`。
- **识别不完整**：若扫描过程中存在无法识别的归档，树顶部会显示识别不完整的警告。

---

## `mcpm-tools mods dep-graph stats`

校验本地保存的依赖图 JSON 快照并输出节点、候选、边与识别失败计数。适合快速检查已导出的快照文件或配合管道统计构图规模。

```text
mcpm-tools mods dep-graph stats [OPTIONS] [FILE]
```

### 参数

| 参数 | 说明 |
| --- | --- |
| `[FILE]` | 本地保存的图 JSON 文件；省略或传入 `-` 时从 stdin 读取。 |

### 选项

| 选项 | 说明 |
| --- | --- |
| `-H`, `--headers` | 在 Raw 模式下输出 TSV 列名表头；Console 模式下忽略。 |

### 示例

```sh
mcpm-tools mods dep-graph stats graph.json
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph stats --raw -H
```

### 输出模式

- **Console**：输出多行统计摘要，包含 `Nodes`、`Candidates`（含 `primary`、`nested`、`external` 细分）、`Edges`、`Empty nodes` 与 `Identification failures`。
- **Raw（`--raw` 或重定向 stdout）**：输出单行 7 列 TSV：

```text
nodes	primary	nested	external	edges	empty_nodes	identification_failures
```

该命令仅在本机运行，不接受 `--ssh`，也不读取 Mod 目录。若省略文件且 stdin 为交互终端或为空，命令返回错误。

全局输出、颜色与日志开关见[通用选项](../README.md#通用选项)。
