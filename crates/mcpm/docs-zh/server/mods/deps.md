# 服务端依赖声明（`mcpm mods deps`）

用于列出已登记服务端中选定 Mod 的直接依赖声明、版本约束、运行端与来源归档路径。此命令仅展示静态声明；依赖健康检查与依赖树分析参见 [`mcpm mods check`](check.md) 与 [`mcpm mods dep-graph`](dep-graph.md)。独立目录版本见 [`mcpm-tools mods deps`](../../mods/deps.md)。

[English](../../../docs/server/mods/deps.md)

---

## `mcpm mods deps`

按服务端声明的加载器读取选中 Mod 文件的元数据，并输出全部直接依赖声明。

```text
mcpm mods deps [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 检查服务端 `mods/` 中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-p`, `--parallelism <COUNT>` | `-a` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10` |
| `--no-cache` | 跳过只读缓存，直接解析归档 |
| `--path-style <STYLE>` | 控制来源归档路径展示格式：`full`（默认）、`inner` 或 `outer` |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列（逗号分隔或重复指定） |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 查看服务端中指定 Mod 的依赖声明
mcpm mods deps -s ./server --modid create

# 输出服务端全部 Mod 的带表头 TSV
mcpm mods deps -s ./server -a --tsv -H

# 输出 JSON 数组并筛选必选依赖
mcpm mods deps -s ./server -a --json | jq '.[] | select(.dep_kind == "required")'

# 仅提取关键列
mcpm mods deps -s ./server -a --tsv --columns modid,dep_kind,dep_modid,version_req
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按文件、加载器与 Mod 分组展示依赖条目 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每条依赖声明一行，默认 9 列（共 11 列可选） |
| `json` | `--json` / `--format json` | 每条依赖声明对应一个对象，输出 JSON 数组 |

### 输出格式

#### Console

```text
File: mods/sodium.jar

Loader: Fabric
  Mod: Sodium (sodium) 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: fabric-api: >=0.100.0 [side=client]
```

#### TSV

共支持 11 列，默认输出前 9 列（`path`、`source`、`loader`、`modid`、`version`、`dep_kind`、`dep_modid`、`version_req`、`side`），可选 `ordering` 与 `reason`：

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	required	fabric-api	>=0.100.0	client
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `path` | 是 | 外层归档路径 |
| `source` | 是 | 按 `--path-style` 格式化的声明归档路径 |
| `loader` | 是 | 加载器 ID |
| `modid` | 是 | 声明方 Mod ID |
| `version` | 是 | 声明方版本号 |
| `dep_kind` | 是 | `required` / `optional` / `recommended` / `suggested` / `breaks` / `conflicts` |
| `dep_modid` | 是 | 目标依赖的 Mod ID |
| `version_req` | 是 | 格式化后的版本约束 |
| `side` | 是 | `client` / `server` / `both`，未声明为空串 |
| `ordering` | 否 | `none` / `before_target` / `after_target`，未声明为空串 |
| `reason` | 否 | 元数据声明的原因文本，未声明为空串 |

#### JSON

结构定义（`VersionConstraint` 定义见 [`mcpm-tools mods info`](../../mods/info.md#json)）：

```ts
type ServerModsDepsOutput = DepItem[];

type DepItem = {
  path: string;
  filename: string;
  source: string[];
  loader: string;
  modid: string;
  name: string;
  version: string;
  dep_kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
  dep_modid: string;
  version_requirement: VersionConstraint;
  side: "client" | "server" | "both" | null;
  ordering: "none" | "before_target" | "after_target" | null;
  reason: string | null;
};
```

示例：

```json
[
  {
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "source": [],
    "loader": "fabric",
    "modid": "sodium",
    "name": "Sodium",
    "version": "0.6.0",
    "dep_kind": "required",
    "dep_modid": "fabric-api",
    "version_requirement": {
      "type": "compare",
      "value": {
        "operator": "greater_or_equal",
        "version": "0.100.0"
      }
    },
    "side": "client",
    "ordering": null,
    "reason": null
  }
]
```

### 备注

- **无依赖条目**：没有任何依赖声明的 Mod 在 TSV 与 JSON 中不产生行或数组元素；0 行数据时传 `-H` 仍输出表头行。
- **部分失败处理**：单个文件解析失败时继续输出其余文件的可用依赖声明，最终以退出码 `1` 退出。
