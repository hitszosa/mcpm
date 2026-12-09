# 服务端依赖图（`mcpm mods dep-graph`）

用于为已登记服务端构建依赖图快照，以及实时或离线查看正反向依赖树。服务端提供 `build` 与 `view` 两个子命令；如需离线统计已保存快照的节点与边规模，请使用 [`mcpm-tools mods dep-graph stats`](../../mods/dep-graph.md#mcpm-tools-mods-dep-graph-stats)。

[English](../../../docs/server/mods/dep-graph.md)

---

## `mcpm mods dep-graph build`

在目标服务端主机上自动使用服务端加载器与运行组件构建依赖图，并将版本化 JSON 快照（`format_version: 2`）导出至本机文件或 `stdout`。

```text
mcpm mods dep-graph build [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `-o`, `--output <FILE>` | 将图 JSON 写入本地文件（覆盖已有文件）；省略时在重定向管道或 `--json` 模式下写入 `stdout` |
| `--external <LOADER:MODID[:VERSION]>` | 追加额外的外部运行组件，可重复指定 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入构图 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量（正整数） |
| `--no-cache` | 跳过只读缓存，直接解析文件 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 构建服务端依赖图并导出到本地文件
mcpm mods dep-graph build -s ./server -o graph.json

# 管道直接传给独立端 dep-graph stats 统计规模
mcpm mods dep-graph build -s ./server --no-cache | mcpm-tools mods dep-graph stats

# 写入文件并输出 JSON 写入回执
mcpm mods dep-graph build -s ./server -o graph.json --json

# 构建远端服务端依赖图并保存至本机
mcpm --ssh 'ssh user@host' mods dep-graph build -s /srv/minecraft -o remote-graph.json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 传 `-o` 时输出写入确认行；重定向且省略 `-o` 时向 `stdout` 写出依赖图 JSON 快照 |
| `json` | `--json` / `--format json` | 省略 `-o` 时向 `stdout` 写出依赖图快照；传 `-o` 时写出文件并输出写入回执 JSON 对象 |

### 输出格式

#### Console

传入 `-o <FILE>` 时输出写入确认行：

```text
Wrote dependency graph to graph.json (4.00KiB (4096 bytes))
```

在重定向或管道中省略 `-o` 时，`stdout` 直接写出完整依赖图 JSON 快照；在交互终端下省略 `-o` 且未传 `--json` 时，命令会提示传入 `-o`、重定向输出或显式指定 `--json`，并以退出码 `1` 退出。

#### JSON

配合 `-o <FILE>` 时的写入回执结构定义：

```ts
type ServerDepGraphBuildReceipt = {
  output: string;
  bytes: number;
  identification_failures: number;
};
```

示例：

```json
{
  "output": "graph.json",
  "bytes": 4096,
  "identification_failures": 0
}
```

省略 `-o` 时，`stdout` 直接输出版本化依赖图快照 JSON（`format_version: 2`）。

### 备注

- **自动环境注入**：自动使用已登记服务端的加载器、Minecraft 版本与运行环境组件，同时支持通过 `--external` 追加额外组件。

---

## `mcpm mods dep-graph view`

实时查询已登记服务端并按筛选规则展示正向依赖或反向被依赖树。若要离线查看已保存的快照文件或管道输入，参见 [`mcpm mods dep-graph view -i`](#mcpm-mods-dep-graph-view--i)。

```text
mcpm mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[LOADER:MODID]...` | 指定根节点（如 `fabric:sodium`），省略时展示图中全部有候选的节点 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--include-disabled` | 实时构图时包含 `.jar.disabled` 文件 |
| `--external <LOADER:MODID[:VERSION]>` | 追加额外的外部运行组件，可重复指定 |
| `--parallelism <COUNT>` | 并发识别的最大数量（仅长选项，`-p` 对应 `--problem`） |
| `--no-cache` | 跳过只读缓存，直接解析文件 |
| `-R`, `--reverse` | 反向模式：沿入边展示依赖目标节点的上游 Mod |
| `-S`, `--ignore-isolated-root` | 隐藏没有可展示子节点的孤立根（别名 `--iir`） |
| `-g`, `--ignore <MOD>` / `-G`, `--ignores <MODS>` / `-X`, `--no-default-ignores` | 控制忽略的相邻 Mod（默认忽略 `minecraft`） |
| `-t`, `--type <TYPE>` / `-T`, `--types <TYPES>` / `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | 筛选关系类别与匹配状态 |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | 筛选依赖问题与重复顶层 Mod |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 实时查看服务端中的依赖问题树
mcpm mods dep-graph view -s ./server -p

# 查看指定 Mod 的反向被依赖树
mcpm mods dep-graph view -s ./server fabric:fabric-api -R

# 输出筛选后的递归 JSON 依赖树
mcpm mods dep-graph view -s ./server -p --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 缩进树形结构展示依赖关系与候选状态 |
| `json` | `--json` / `--format json` | 输出包含递归 `children` 树的 JSON 对象 |

### 输出格式

#### Console

```text
[fabric:iris]@1.8.0
└─── (required)[sodium] [no candidate] >=0.6.0
```

节点与候选标记（`[no candidate]`、`[duplicate primary: N]`、`[shared]`、`[cycle]` 及重定向下的 `[matched]` / `[unmatched]` / `[unknown]`）与 [`mcpm-tools mods dep-graph view`](../../mods/dep-graph.md#console-1) 一致。

#### JSON

结构定义（`Dependency` 定义见 [`mcpm-tools mods info`](../../mods/info.md#json)）：

```ts
type ServerDepGraphViewOutput = {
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

- **默认关系集合**：未传 `-t` / `-T` 时默认展示 `required`、`breaks` 与 `conflicts` 并忽略 `minecraft`；传入 `-p` / `--problem` 时自动检查 `minecraft` 并隐藏无关孤立根。

---

## `mcpm mods dep-graph view -i`

从本地保存的依赖图快照文件或标准输入离线读取并筛选展示依赖树，完全在本机执行。

```text
mcpm mods dep-graph view -i <FILE> [OPTIONS] [LOADER:MODID]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-i`, `--from-file <FILE>` | 离线读取本地保存的图 JSON 文件（别名 `--input`）；传入 `-` 时从 stdin 读取 |
| `[LOADER:MODID]...` | 指定根节点，省略时展示图中全部有候选的节点 |
| `-R`, `--reverse` / `-S`, `--ignore-isolated-root` | 控制反向依赖视角与隐藏孤立根 |
| `-g`, `--ignore` / `-G`, `--ignores` / `-X`, `--no-default-ignores` | 控制忽略的相邻 Mod |
| `-t`, `--type` / `-T`, `--types` / `-r`, `--rule` | 筛选关系类别与匹配状态 |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | 筛选依赖问题与重复顶层 Mod |

离线模式与 `--ssh` 及实时构图选项（`-s`、`--no-cache`、`--include-disabled`、`--external`、`--parallelism`）互斥。

### 示例

```sh
# 离线查看已保存快照的问题树并输出 JSON
mcpm mods dep-graph view -i graph.json --problem --json

# 管道隐式进入离线模式
mcpm mods dep-graph build -s ./server | mcpm mods dep-graph view -p
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 缩进树形结构展示依赖关系 |
| `json` | `--json` / `--format json` | 输出与实时模式相同的 `ServerDepGraphViewOutput` JSON 对象 |

### 输出格式

#### Console

```text
[fabric:sodium]@0.6.0
└─── (required)[fabric-api]@0.105.0 >=0.100.0
```

#### JSON

与实时模式 [`dep-graph view`](#json-1) 使用相同的 `ServerDepGraphViewOutput` 结构：

```ts
type ServerDepGraphOfflineViewOutput = ServerDepGraphViewOutput;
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

- **自动管道离线模式**：省略 `-i` 且未显式传入 `-s`、`--ssh` 或其他实时选项，同时重定向 stdin 含有非空数据时，自动从 stdin 读取图 JSON 走离线模式。
