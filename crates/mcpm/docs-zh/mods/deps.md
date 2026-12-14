# 依赖声明（`mcpm-tools mods deps`）

用于列出一个或多个 Mod 文件中每个已识别 Mod 的直接依赖声明、版本约束、运行端与来源归档路径。此命令仅展示静态声明，如需依赖健康检查或依赖树分析，请参见 [`mods check`](check.md) 与 [`mods dep-graph`](dep-graph.md)。服务端版本见 [`mcpm mods deps`](../server/mods/deps.md)。

[English](../../docs/mods/deps.md)

---

## `mcpm-tools mods deps`

解析选中 Mod 文件的加载器元数据，按文件、加载器与 Mod 输出全部直接依赖声明。

```text
mcpm-tools mods deps [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` | 仅按文件路径匹配，可重复指定 |
| `--modid <MODID>` | 仅按精确 Mod ID 匹配，可重复指定 |
| `--name <NAME>` | 仅按精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 检查目标目录中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `-a` 的目标目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`） |
| `-p`, `--parallelism <COUNT>` | `-a` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10` |
| `--no-cache` | 跳过只读缓存，直接解析归档 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录，与 `--no-cache` 互斥 |
| `--path-style <STYLE>` | 控制来源归档路径展示格式：`full`（默认）、`inner` 或 `outer` |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COLUMN>` | 选择单个 **TSV** 输出列，可重复指定 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看单个 Mod 的直接依赖声明
mcpm-tools mods deps ./mods/create.jar

# 输出目录下全部 Mod 的带表头 TSV
mcpm-tools mods deps -d ./mods -a --tsv -H

# 仅提取指定列并跳过缓存
mcpm-tools mods deps ./mods/example.jar --no-cache --tsv --columns modid,dep_kind,dep_modid,version_req

# 输出 JSON 数组并筛选必选依赖
mcpm-tools mods deps -d ./mods -a --json | jq '.[] | select(.dep_kind == "required")'

# 通过 SSH 在远端主机查询
mcpm-tools --ssh 'ssh user@host' mods deps -d /srv/mods --modid create --tsv -H
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按文件、加载器与 Mod 分组展示依赖条目 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每条依赖声明输出一行，默认 9 列（共 11 列可选） |
| `json` | `--json` / `--format json` | 每条依赖声明对应一个对象，输出 JSON 数组 |

### 输出格式

#### Console

按外层文件、加载器与 Mod 分组展示依赖列表；无依赖声明的 Mod 显示 `Dependencies: none declared`：

```text
File: mods/sodium.jar

Loader: Fabric
  Mod: Sodium (sodium) 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: fabric-api: >=0.100.0 [side=client; ordering=after target]
    breaks: legacy: *
```

#### TSV

共支持 11 列，默认输出前 9 列，可通过 `--columns` / `--column` 选入 `ordering` 与 `reason` 或任意子集：

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	required	fabric-api	>=0.100.0	client
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	breaks	legacy	*	
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `path` | 是 | 外层归档路径 |
| `source` | 是 | 声明所在归档路径，遵循 `--path-style` |
| `loader` | 是 | 小写加载器 ID（`forge`、`neoforge`、`fabric`） |
| `modid` | 是 | 声明方 Mod ID |
| `version` | 是 | 声明方版本号 |
| `dep_kind` | 是 | 依赖类型：`required` / `optional` / `recommended` / `suggested` / `breaks` / `conflicts` |
| `dep_modid` | 是 | 目标依赖的 Mod ID |
| `version_req` | 是 | 格式化后的版本约束（如 `*`、`>=1.20.1`、`(^1.0.0 && <2.0.0)`） |
| `side` | 是 | 运行端限定：`client` / `server` / `both`，未声明为空串 |
| `ordering` | 否 | 加载顺序：`none` / `before_target` / `after_target`，未声明为空串 |
| `reason` | 否 | 元数据声明的原因文本，未声明为空串 |

#### JSON

结构定义（`VersionConstraint` 定义见 [`mods info`](info.md#json)）：

```ts
type DepsOutput = DepItem[];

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

- **无依赖声明行**：TSV 与 JSON 中，没有声明任何依赖的 Mod 不产生数据行或数组元素；0 行结果时传入 `-H` 仍输出表头行。
- **部分失败处理**：单个文件或加载器解析失败时继续输出其余文件的可用结果，最终以退出码 `1` 退出；JSON 模式下 `path` 与 `source` 保留原始数组形态，不受 `--path-style` 影响。
