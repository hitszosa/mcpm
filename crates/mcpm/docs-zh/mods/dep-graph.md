# 依赖图（`mcpm-tools mods dep-graph`）

用于从 Mod 目录构建依赖图快照、实时或离线查看正反向依赖树，以及统计已保存快照的节点与边规模。针对已登记服务端的依赖图命令见 [`mcpm mods dep-graph`](../server/mods/dep-graph.md)。

[English](../../docs/mods/dep-graph.md)

---

## `mcpm-tools mods dep-graph build`

扫描指定目录中的 Mod 文件，构建依赖图并导出为版本化 JSON 快照（`format_version: 2`），供后续离线分析或通过管道传给 `view` 与 `stats`。

```text
mcpm-tools mods dep-graph build [OPTIONS] [DIR]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[DIR]` | 包含 Mod 文件的目录，默认 `.`；仅扫描该目录顶层 |
| `-o`, `--output <FILE>` | 将图 JSON 写入指定本地文件（覆盖已有文件）；省略时在重定向管道或 `--json` 模式下写入 `stdout` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`） |
| `--external <LOADER:MODID[:VERSION]>` | 添加外部运行组件，可重复指定；省略版本时按标识直接匹配 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入构图；默认仅扫描启用的 `.jar` 文件 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量（正整数） |
| `--no-cache` | 跳过只读缓存，直接解析文件；与 `--cache-dir` 互斥 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录替代 `~/.mcpm/cache/mods` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 构建依赖图并保存到本地文件
mcpm-tools mods dep-graph build ./mods -o graph.json

# 指定加载器与外部运行组件
mcpm-tools mods dep-graph build ./mods -l fabric --external fabric:minecraft:1.21.1 -o graph.json

# 通过管道直接传给 dep-graph view 排查问题
mcpm-tools mods dep-graph build ./mods --include-disabled -p 4 | mcpm-tools mods dep-graph view --problem

# 在终端显式输出快照 JSON，或配合 -o 输出写入回执 JSON
mcpm-tools mods dep-graph build ./mods --json
mcpm-tools mods dep-graph build ./mods -o graph.json --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 传 `-o` 时输出写入确认行；重定向且省略 `-o` 时向 `stdout` 写出依赖图 JSON 快照 |
| `json` | `--json` / `--format json` | 省略 `-o` 时向 `stdout` 写出依赖图快照；传 `-o` 时写出文件并向 `stdout` 输出写入回执对象 |

### 输出格式

#### Console

传入 `-o <FILE>` 时输出写入确认行：

```text
Wrote dependency graph to graph.json (4.00KiB (4096 bytes))
```

在重定向或管道中省略 `-o` 时，`stdout` 直接写出完整的依赖图 JSON 快照，诊断信息输出至 `stderr`。在交互终端下省略 `-o` 且未传 `--json` 时，命令会提示传入 `-o`、重定向输出或显式指定 `--json`，并以退出码 `1` 退出。

#### JSON

配合 `-o <FILE>` 时的写入回执结构定义：

```ts
type DepGraphBuildReceipt = {
  output: string;
  bytes: number;
  identification_failures: number;
};
```

示例（配合 `-o graph.json`）：

```json
{
  "output": "graph.json",
  "bytes": 4096,
  "identification_failures": 0
}
```

省略 `-o` 时，`stdout` 直接输出完整的版本化依赖图快照 JSON（`format_version: 2`），与 `-o` 写入磁盘的文件内容一致。

### 备注

- **递归内嵌识别**：构图时会递归识别各加载器声明的内嵌 JAR；单个文件识别失败记录在快照的 `identification_failures` 中，其余成功条目正常导出。
- **远端执行**：配合 `--ssh` 时在远端主机扫描目录并构建依赖图，结果导出至本机。

---

## `mcpm-tools mods dep-graph view`

实时扫描目标目录并按筛选规则展示 Mod 的正向依赖或反向被依赖树。若要从已保存的快照文件或管道离线查看，参见 [`mcpm-tools mods dep-graph view -i`](#mcpm-tools-mods-dep-graph-view--i)。

```text
mcpm-tools mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[LOADER:MODID]...` | 指定根节点（如 `fabric:sodium`），可传多个；省略时展示图中全部有候选的节点 |
| `-d`, `--directory <DIR>` | 实时扫描的 Mod 目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`） |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入实时构图 |
| `--external <LOADER:MODID[:VERSION]>` | 添加外部运行组件，可重复指定 |
| `--parallelism <COUNT>` | 并发识别的最大数量（仅长选项，`-p` 对应 `--problem`） |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为 |
| `-R`, `--reverse` | 反向模式：沿入边展示依赖目标节点的上游 Mod |
| `-S`, `--ignore-isolated-root` | 隐藏没有可展示子节点的孤立根（别名 `--iir`），选中的重复顶层 Mod 除外 |
| `-g`, `--ignore <MOD>` | 忽略指定相邻 Mod（`loader:id`、`:id` 或 `id`），可重复指定 |
| `-G`, `--ignores <MODS>` | 逗号分隔的忽略列表，与 `--ignore` 合并生效 |
| `-X`, `--no-default-ignores` | 关闭默认的 `minecraft` 忽略项，显式忽略项仍生效 |
| `-t`, `--type <TYPE>` | 展示的关系类别：`required`、`optional`、`recommended`、`suggested`、`breaks`/`break`、`conflicts`/`conflict`，可重复指定并替换默认集合 |
| `-T`, `--types <TYPES>` | 逗号分隔的关系类别列表，与 `--type` 合并生效 |
| `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | 按匹配状态筛选指定类别的边（`matched`、`unmatched`、`unknown` 或 `all`）；同类别以最后一条为准 |
| `-p`, `--problem` | 仅展示依赖或冲突问题与重复顶层 Mod；自动检查 `minecraft` 并隐藏无关孤立根 |
| `--duplicate-primary` | 选出重复顶层 Mod 及其上下文路径，与 `--rule` 结果取并集；与 `--no-duplicate-primary` 互斥 |
| `--no-duplicate-primary` | 关闭重复顶层 Mod 筛选（覆盖 `--problem` 默认行为），已可见节点上的重复标记仍保留 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 实时查看目录中的所有依赖问题树
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p

# 查看指定 Mod 的反向被依赖树
mcpm-tools mods dep-graph view -d ./mods fabric:fabric-api -R

# 展示全部关系类型并隐藏孤立根
mcpm-tools mods dep-graph view -d ./mods -T required,optional,breaks,conflicts -S

# 输出筛选后的递归 JSON 依赖树
mcpm-tools mods dep-graph view -d ./mods -p --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 缩进树形结构展示依赖关系与候选状态 |
| `json` | `--json` / `--format json` | 输出包含递归 `children` 树的 JSON 对象 |

### 输出格式

#### Console

按缩进树形结构展示每个根节点及其子节点，若存在识别失败则在顶部输出一次提示：

```text
Identification: incomplete (1 failed loader attempts)
[fabric:iris]@1.8.0
├─── (required)[sodium] [no candidate] >=0.6.0
└─── (required)[cloth-config] [2 candidates] *
     ├─── [primary @15.0.140] [matched]
     └─── [external] [unknown]
```

节点标记说明：
- `[no candidate]`：图中不存在候选。
- `[duplicate primary: N]`：同一 `(loader, modid)` 存在多个顶层启用声明。
- `[shared]`：正向视图中已在更浅层级展开的共享节点。
- `[cycle]`：指向当前祖先的循环引用边。
- `[matched]` / `[unmatched]` / `[unknown]`：重定向输出中附带的候选匹配判定标记。

#### JSON

结构定义（`Dependency` 定义见 [`mods info`](info.md#json)）：

```ts
type DepGraphViewOutput = {
  reverse: boolean;
  identification_failures: number;
  trees: TreeItem[];
};

type CandidateView =
  | { kind: "external"; version: string | null }
  | { kind: "primary"; version: string }
  | { kind: "nested"; version: string };

type TreeItem =
  | {
      kind: "node";
      identifier: {
        loader: string;
        id: string;
      };
      root: boolean;
      candidates:
        | { kind: "missing" }
        | { kind: "one"; candidate: CandidateView }
        | { kind: "multiple"; count: number };
      duplicate_primary: number | null;
      relation: Dependency | null;
      state: "matched" | "unmatched" | "unknown" | null;
      folded: "cycle" | "shared" | null;
      children: TreeItem[];
    }
  | {
      kind: "candidate";
      candidate: CandidateView;
      relation: Dependency | null;
      state: "matched" | "unmatched" | "unknown" | null;
      children: TreeItem[];
    };
```

示例：

```json
{
  "reverse": false,
  "identification_failures": 0,
  "trees": [
    {
      "kind": "node",
      "identifier": {
        "loader": "fabric",
        "id": "sodium"
      },
      "root": true,
      "candidates": {
        "kind": "one",
        "candidate": {
          "kind": "primary",
          "version": "0.6.0"
        }
      },
      "duplicate_primary": null,
      "relation": null,
      "state": null,
      "folded": null,
      "children": []
    }
  ]
}
```

### 备注

- **默认关系与忽略**：未传 `-t` / `-T` 时默认展示 `required`、`breaks` 与 `conflicts`，并默认忽略 `minecraft`。显式查询的根节点始终保留。
- **正向与反向展开**：正向视图中同一节点在最浅依赖层级展开，其余位置标记 `[shared]`；反向视图（`-R`）沿入边完整展开路径，边标签以 `parent:` 表示该来源 Mod 对父节点的约束。

---

## `mcpm-tools mods dep-graph view -i`

从本地保存的依赖图快照文件或标准输入离线读取并筛选展示依赖树，完全在本机执行，无需扫描 Mod 目录。

```text
mcpm-tools mods dep-graph view -i <FILE> [OPTIONS] [LOADER:MODID]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-i`, `--from-file <FILE>` | 离线读取本地依赖图 JSON 文件（别名 `--input`）；传入 `-` 时从 stdin 读取 |
| `[LOADER:MODID]...` | 指定根节点（如 `fabric:sodium`），省略时展示全部有候选的节点 |
| `-R`, `--reverse` | 反向模式：沿入边展示依赖目标节点的上游 Mod |
| `-S`, `--ignore-isolated-root` | 隐藏没有可展示子节点的孤立根（别名 `--iir`） |
| `-g`, `--ignore <MOD>` / `-G`, `--ignores <MODS>` / `-X`, `--no-default-ignores` | 控制忽略的相邻 Mod |
| `-t`, `--type <TYPE>` / `-T`, `--types <TYPES>` / `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | 筛选展示的关系类别与匹配状态 |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | 筛选依赖问题与重复顶层 Mod |

离线模式与 `--ssh` 及实时构图选项（`-d`、`-l`、`-L`、`--no-cache`、`--cache-dir`、`--include-disabled`、`--external`、`--parallelism`）互斥。

### 示例

```sh
# 从已保存的快照文件查看问题树
mcpm-tools mods dep-graph view -i graph.json -p

# 显式从 stdin 读取快照并输出 JSON
cat graph.json | mcpm-tools mods dep-graph view -i - --problem --json

# 管道隐式进入离线模式（未传实时选项与 --ssh 且 stdin 为非空快照）
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph view fabric:sodium -R
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 缩进树形结构展示依赖关系 |
| `json` | `--json` / `--format json` | 输出与实时模式相同的 `DepGraphViewOutput` JSON 对象 |

### 输出格式

#### Console

与实时模式 [`dep-graph view`](#console-1) 输出格式一致：

```text
[fabric:sodium]@0.6.0
└─── (required)[fabric-api]@0.105.0 >=0.100.0
```

#### JSON

与实时模式 [`dep-graph view`](#json-1) 使用相同的 `DepGraphViewOutput` 结构：

```ts
type DepGraphOfflineViewOutput = DepGraphViewOutput;
```

```json
{
  "reverse": false,
  "identification_failures": 0,
  "trees": [
    {
      "kind": "node",
      "identifier": {
        "loader": "fabric",
        "id": "sodium"
      },
      "root": true,
      "candidates": {
        "kind": "one",
        "candidate": {
          "kind": "primary",
          "version": "0.6.0"
        }
      },
      "duplicate_primary": null,
      "relation": null,
      "state": null,
      "folded": null,
      "children": []
    }
  ]
}
```

### 备注

- **自动管道离线模式**：即使省略 `-i`，当未显式传入任何实时选项与 `--ssh` 且重定向 stdin 包含非空数据时，命令会自动按离线模式读取 stdin 中的图 JSON。

---

## `mcpm-tools mods dep-graph stats`

离线校验本地保存的依赖图 JSON 快照并统计节点、候选、边与识别失败计数。

```text
mcpm-tools mods dep-graph stats [OPTIONS] [FILE]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[FILE]` | 本地保存的图 JSON 文件；省略或传入 `-` 时从 stdin 读取 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COLUMN>` | 选择单个 **TSV** 输出列，可重复指定 |

全局选项见 [总览](../README.md)（该命令仅在本机离线运行，不支持 `--ssh`）。

### 示例

```sh
# 统计本地快照文件
mcpm-tools mods dep-graph stats graph.json

# 配合管道输出带表头的 TSV
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph stats --tsv -H

# 输出 JSON 统计对象
mcpm-tools mods dep-graph stats graph.json --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 输出 5 行统计摘要 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出单行 7 列统计表，支持 `-H` 与 `--columns` / `--column` |
| `json` | `--json` / `--format json` | 输出包含 7 个整数字段的 JSON 对象 |

### 输出格式

#### Console

```text
Nodes: 5
Candidates: 4 (primary: 2, nested: 1, external: 1)
Edges: 3
Empty nodes: 1
Identification failures: 0
```

#### TSV

默认输出全部 7 列：

```text
nodes	primary	nested	external	edges	empty_nodes	identification_failures
5	2	1	1	3	1	0
```

| 列名 | 说明 |
| --- | --- |
| `nodes` | 节点总数 |
| `primary` | 顶层 Mod 候选数 |
| `nested` | 嵌套 Mod 候选数 |
| `external` | 外部运行组件候选数 |
| `edges` | 依赖与冲突边总数 |
| `empty_nodes` | 无候选的空节点数 |
| `identification_failures` | 识别失败次数 |

#### JSON

结构定义：

```ts
type DepGraphStatsOutput = {
  nodes: number;
  empty_nodes: number;
  external: number;
  primary: number;
  nested: number;
  edges: number;
  identification_failures: number;
};
```

示例：

```json
{
  "nodes": 5,
  "empty_nodes": 1,
  "external": 1,
  "primary": 2,
  "nested": 1,
  "edges": 3,
  "identification_failures": 0
}
```

### 备注

- **输入校验**：省略 `[FILE]` 且 stdin 为交互终端或内容为空时返回错误。
- **候选总数**：总候选数等于 `primary + nested + external`。
