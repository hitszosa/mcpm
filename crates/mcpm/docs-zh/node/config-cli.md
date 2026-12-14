# 命令行配置管理（`mcpm node config`）

用于从命令行查看、读取、原子修改、合并补丁、校验和自省 Velocity 节点的 [`node.toml`](config.md) 与 `velocity.toml`。同样支持通过顶层 `mcpm config` 自动路由调用。

```text
mcpm node config [OPTIONS] [CONF] [COMMAND]
```

[English](../../docs/node/config-cli.md)

## 公共参数

### 目标工作区

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 目标 Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |

### 目标文件 `[CONF]`

省略 `[CONF]` 时默认指向 `conf`（`node.toml`）；省略 `[COMMAND]` 时默认执行 `show`。

| `[CONF]` 值 | 别名 | 对应文件 |
| --- | --- | --- |
| `conf` | `default`、`node` | `node.toml`（严格 Schema 校验） |
| `velocity` | — | 工作目录下的 `velocity.toml`（动态 TOML，含集群路由保护） |

全局选项见 [总览](../README.md)。

---

## `mcpm node config [CONF] show`

按结构化视图展示整份 `node.toml` 或 `velocity.toml`（别名 `view`；省略子命令时默认执行）。

```text
mcpm node config [CONF] [show] [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--show-secrets` | 展示敏感字段明文（默认脱敏） |
| `-H`, `--headers` | 在 **TSV** 模式首行输出表头 |
| `--columns <COLS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COL>` | 选择单个 **TSV** 输出列，可重复传入 |

### 示例

```sh
# 查看 node.toml（省略 show）
mcpm node config -s ./proxy

# 查看 velocity.toml 并以带表头的 TSV 输出
mcpm node config -s ./proxy velocity show --tsv -H

# 仅提取 TSV 中的 key 与 value 列
mcpm node config -s ./proxy velocity show --tsv -H --columns key,value

# 输出整份配置的 JSON 对象
mcpm node config -s ./proxy show --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按节和声明顺序展示配置键值 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出 4 列叶节点 TSV，支持 `-H` 与 `--columns` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
node.toml at /srv/proxy/node.toml
  version = 1
  [entry]
    type = "jar"
    path = "velocity.jar"
  [jvm]
    maximumHeap = "1G"
  [proxy]
    port = 25577
```

#### TSV

按声明顺序输出每个叶节点，默认 4 列：

```text
key	value_type	value	redacted
version	integer	1	false
entry.type	string	jar	false
entry.path	string	velocity.jar	false
jvm.maximumHeap	string	1G	false
proxy.port	integer	25577	false
```

| 列名 | 说明 |
| --- | --- |
| `key` | 规范 TOML 点分键路径 |
| `value_type` | `string` / `integer` / `float` / `boolean` / `datetime` / `array` / `table` / `array_of_tables` |
| `value` | 标量输出原文本，数组与数组表输出单行 JSON |
| `redacted` | `true` 或 `false` |

#### JSON

结构定义：

```ts
type ConfigShowOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  data: Record<string, unknown>;
  raw: string | null; // 不带 --raw-file 时为 null
  secrets_redacted: string[];
};
```

示例：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "data": {
    "version": 1,
    "entry": {
      "type": "jar",
      "path": "velocity.jar"
    },
    "proxy": {
      "port": 25577
    }
  },
  "raw": null,
  "secrets_redacted": []
}
```

### 备注

- **空表行为**：Console 与 JSON 保留显式空表（如 `[forced-hosts]`）；TSV 仅对叶节点产出数据行（0 行数据时传 `-H` 仍输出表头行）。

---

## `mcpm node config [CONF] show --raw-file`

直接输出 `node.toml` 或 `velocity.toml` 在磁盘上的原始文件内容，便于备份、比对或管道传输。

```text
mcpm node config [CONF] show --raw-file [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--raw-file` | 直接输出配置文件磁盘原文 |
| `--show-secrets` | 展示敏感字段明文 |

### 示例

```sh
# 导出 velocity.toml 原文到备份文件
mcpm node config -s ./proxy velocity show --raw-file > velocity.bak.toml

# 以 JSON 格式获取配置树与原文文本
mcpm node config -s ./proxy show --raw-file --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 直接输出文件原始文本内容 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象，`raw` 字段填充完整原文 |

### 输出格式

#### Console

```toml
version = 1

[entry]
type = "jar"
path = "velocity.jar"

[proxy]
port = 25577
```

#### JSON

与 [`show`](#json) 使用相同的 `ConfigShowOutput` 结构，其中 `raw` 为磁盘原文字符串：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "data": {
    "version": 1,
    "entry": {
      "type": "jar",
      "path": "velocity.jar"
    },
    "proxy": {
      "port": 25577
    }
  },
  "raw": "version = 1\n\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n\n[proxy]\nport = 25577\n",
  "secrets_redacted": []
}
```

### 备注

- **适用场景**：适合原样导出含注释的配置文件；需要逐键提取或筛选列时使用不带 `--raw-file` 的 `show` 或 `get`。

---

## `mcpm node config [CONF] get`

按完整键路径或快捷名精确读取一个或多个配置项。

```text
mcpm node config [CONF] get [OPTIONS] [KEY...]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[KEY...]` | 要读取的键路径或快捷名，未传 `-i` 时必填 |
| `-i`, `--stdin` | 从标准输入逐行读取键名 |
| `--default <VALUE>` | 键缺失时返回的回退字符串值 |

### 示例

```sh
# 通过快捷名读取代理端口覆盖
mcpm node config -s ./proxy get port

# 同时读取 velocity.toml 多个键
mcpm node config -s ./proxy velocity get bind show-max-players

# 键缺失时提供默认值
mcpm node config -s ./proxy velocity get motd --default "Velocity Proxy"

# 以 JSON 读取
mcpm node config -s ./proxy get port --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 按查询顺序输出规范键路径与值 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

标量与数组按 `<key> = <value>` 输出（命中 `--default` 时末尾附 `(default)`），子表与数组表在 `<key>:` 下方缩进展开：

```text
proxy.port = 25577
```

```text
motd = "Velocity Proxy" (default)
```

#### JSON

结构定义：

```ts
type ConfigGetOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  entries: {
    query: string;
    key: string;
    value_type: string;
    value: unknown;
    default_used: boolean;
  }[];
};
```

示例：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "entries": [
    {
      "query": "port",
      "key": "proxy.port",
      "value_type": "integer",
      "value": 25577,
      "default_used": false
    }
  ]
}
```

### 备注

- **缺失键处理**：未传入 `--default` 且任意查询键不存在时，向 `stderr` 报告缺失键并以退出码 `1` 退出。

---

## `mcpm node config [CONF] set`

原子设置、追加或移除一个或多个配置键，校验通过后写回磁盘并保留原文件注释、排版与权限。

```text
mcpm node config [CONF] set [OPTIONS] <EXPR>...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<EXPR>...` | 赋值表达式：`KEY=VALUE`、`KEY+=VALUE` 或 `KEY-=VALUE` |
| `--type <TYPE>` | 值类型：`auto`（默认）、`string`、`int`、`float`、`bool`、`toml`、`json` |
| `--create` | `velocity.toml` 尚不存在时先从 Velocity JAR 提取默认模板创建 |
| `-f`, `--force` | 修改受 `[cluster]` 托管的 `velocity.toml` 路由键或 `servers.try` |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |
| `--show-secrets` | 展示变更记录中的敏感字段明文 |

### 示例

```sh
# 修改 node.toml 中的端口与最大堆内存
mcpm node config -s ./proxy set port=25577 jvm.maximumHeap=1G

# 向 node.toml 写入集群子服配置
mcpm node config -s ./proxy set 'cluster.servers.lobby={path = "../lobby", port = "auto"}'

# 若 velocity.toml 尚未生成则先创建再修改
mcpm node config -s ./proxy velocity set show-max-players=500 --create

# 预览修改而不写入磁盘
mcpm node config -s ./proxy set port=25578 --dry-run

# 强制修改受集群托管的 servers.try 并输出 JSON
mcpm node config -s ./proxy velocity set 'servers.try=["lobby","fallback"]' -f --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出变更摘要与差异，`stderr` 输出运行中提示与告警 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

`stdout` 输出操作标题与缩进变更行（`+` 新增、`~` 修改、`-` 删除；`--dry-run` 带 `[dry-run]` 前缀）：

```text
Updated velocity.toml at /srv/proxy/velocity.toml
  ~ show-max-players: 500 -> 1000
```

节点正在运行且产生实际写入时，`stderr` 附加提示：

```text
note: Velocity node is currently running; run `reload` or restart it for changes to take effect.
```

#### JSON

结构定义：

```ts
type ConfigMutateOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  created: boolean;
  changed: boolean;
  dry_run: boolean;
  running: boolean;
  changes: {
    key: string;
    op: "set" | "unset";
    before: unknown | null;
    after: unknown | null;
    redacted: boolean;
  }[];
  warnings: string[];
};
```

示例：

```json
{
  "domain": "node",
  "target": "velocity",
  "file": "/srv/proxy/velocity.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": true,
  "changes": [
    {
      "key": "show-max-players",
      "op": "set",
      "before": 500,
      "after": 1000,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **集群路由保护**：`node.toml` 启用 `[cluster]` 时，修改受托管的 `velocity.toml` 路由键或受 `cluster.try` 托管的 `servers.try` 需显式传入 `-f`/`--force`。
- **类型解析**：对 `velocity.toml` 使用 `--type auto` 时，已有键沿用原类型，新建键识别布尔、十进制数字、TOML 数组/内联表与引号字符串，其余文本按字符串写入；必要时用 `--type` 显式指定。

---

## `mcpm node config [CONF] unset`

原子删除一个或多个配置键（别名 `del`、`rm`），同时保留显式声明的空 `[section]` 表头（如 `[servers]`、`[forced-hosts]`）。

```text
mcpm node config [CONF] unset [OPTIONS] [KEY...]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[KEY...]` | 待删除的键列表，未传 `-i` 时必填 |
| `-i`, `--stdin` | 从标准输入逐行读取键名 |
| `-f`, `--force` | 允许删除受 `[cluster]` 托管的 `velocity.toml` 路由键 |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |

### 示例

```sh
# 删除代理端口覆盖
mcpm node config -s ./proxy unset proxy.port

# 删除带点号的 forced-hosts 条目
mcpm node config -s ./proxy velocity rm forced-hosts."legacy.example.com"
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出变更摘要与 `- <key> (was <value>)` 明细 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Updated node.toml at /srv/proxy/node.toml
  - proxy.port (was 25577)
```

#### JSON

与 [`set`](#json-3) 使用相同的 `ConfigMutateOutput` 结构：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "proxy.port",
      "op": "unset",
      "before": 25577,
      "after": null,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **幂等删除**：目标键不存在时以退出码 `0` 返回，输出 `No changes to ...`（JSON 中 `changed: false`）。

---

## `mcpm node config [CONF] patch`

按标准 **RFC 7396 JSON Merge Patch** 原子合并配置变更：嵌套对象递归合并、`null` 删除对应键、标量与数组整体替换。

```text
mcpm node config [CONF] patch [OPTIONS] ([PATCH] | --file <PATH> | -i | --stdin)
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATCH]` | 内联 JSON Merge Patch 字符串，与 `--file`、`-i` 互斥 |
| `--file <PATH>` | 从文件读取 JSON Merge Patch，与 `[PATCH]`、`-i` 互斥 |
| `-i`, `--stdin` | 从标准输入读取 JSON Merge Patch，与 `[PATCH]`、`--file` 互斥 |
| `--create` | `velocity.toml` 尚不存在时先从 Velocity JAR 提取默认模板创建 |
| `-f`, `--force` | 允许修改受 `[cluster]` 托管的 `velocity.toml` 路由键 |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |
| `--show-secrets` | 展示变更记录中的敏感字段明文 |

### 示例

```sh
# 内联合并修改端口与最大堆内存
mcpm node config -s ./proxy patch '{"proxy":{"port":25577},"jvm":{"maximumHeap":"2G"}}'

# 从文件合并补丁到 velocity.toml
mcpm node config -s ./proxy velocity patch --file ./velocity-patch.json --create

# 通过标准输入合并补丁并输出 JSON
echo '{"proxy":{"port":null}}' | mcpm node config -s ./proxy patch -i --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出变更摘要与差异，`stderr` 输出运行中提示与告警 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Updated node.toml at /srv/proxy/node.toml
  + proxy.port = 25577
  ~ jvm.maximumHeap: "1G" -> "2G"
```

#### JSON

与 [`set`](#json-3) 使用相同的 `ConfigMutateOutput` 结构：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "proxy.port",
      "op": "set",
      "before": null,
      "after": 25577,
      "redacted": false
    },
    {
      "key": "jvm.maximumHeap",
      "op": "set",
      "before": "1G",
      "after": "2G",
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **原子写入**：整个补丁校验通过后一次性落盘，校验失败时原文件保持原样。

---

## `mcpm node config [CONF] validate`

只读校验 `node.toml`、`velocity.toml`，或通过 `--all` 一次校验全部节点配置文件（别名 `check`）。

```text
mcpm node config [CONF] validate [--all]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--all` | 一次校验 `node.toml` 与 `velocity.toml` |

### 示例

```sh
# 校验 node.toml
mcpm node config -s ./proxy validate

# 一次校验 node.toml 与 velocity.toml
mcpm node config -s ./proxy validate --all

# 以 JSON 输出校验结果
mcpm node config -s ./proxy validate --all --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件展示校验状态与错误详情 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下使用 `✓` / `-` / `✗` 标注文件状态：

```text
✓ node.toml      valid    /srv/proxy/node.toml
- velocity.toml  missing  /srv/proxy/velocity.toml
```

重定向（非终端）下使用 `[OK]` / `[MISSING]` / `[INVALID]` 标签：

```text
[OK] node.toml  /srv/proxy/node.toml
[MISSING] velocity.toml  /srv/proxy/velocity.toml
```

#### JSON

结构定义：

```ts
type ConfigValidateOutput = {
  domain: "node";
  valid: boolean;
  files: {
    target: "conf" | "velocity";
    file: string | null; // 当 node.toml 无法解析路径时为 null
    exists: boolean | null; // 路径无法解析或无法访问时为 null
    valid: boolean;
    errors: string[];
  }[];
};
```

示例：

```json
{
  "domain": "node",
  "valid": true,
  "files": [
    {
      "target": "conf",
      "file": "/srv/proxy/node.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "velocity",
      "file": "/srv/proxy/velocity.toml",
      "exists": false,
      "valid": true,
      "errors": []
    }
  ]
}
```

### 备注

- **`velocity.toml` 缺失状态**：使用 `--all` 时，尚未生成的 `velocity.toml` 记为 `exists: false, valid: true`；显式执行 `velocity validate` 且文件不存在时报告为无效。
- **失败退出码**：存在非法配置时输出完整校验报告并以退出码 `1` 退出。

---

## `mcpm node config [CONF] schema`

查询 `node.toml`（严格 Schema）或 `velocity.toml`（动态 Schema）的字段定义、类型、枚举/自定义可选值、适用变体标记与快捷名（别名 `fields`）。

```text
mcpm node config [CONF] schema [PREFIX]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PREFIX]` | 可选字段路径前缀、数组表项路径（如 `restart_on`、`restart_on[]`）、具体动态映射路径（如 `cluster.servers.lobby.port`）或快捷名过滤（如 `cluster`、`jvm`、`proxy`） |

### 示例

```sh
# 列出 node.toml 全部字段定义
mcpm node config -s ./proxy schema

# 仅查看 cluster 下属字段（也支持用具体路由名匹配通配字段）
mcpm node config -s ./proxy schema cluster
mcpm node config -s ./proxy schema cluster.servers.lobby.port

# 查看 Velocity 节点的 [[restart_on]] 自动重启规则字段
mcpm node config -s ./proxy schema restart_on

# 以 JSON 导出字段 Schema
mcpm node config -s ./proxy schema proxy --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示字段名、类型、必选/条件必选/可选标记、`[Available ...]` 适用变体、快捷名与说明 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Schema for node.toml (strict)
  proxy.port  u16  [optional]  (port, p)
    Velocity proxy listen port override.
  proxy.extraArguments  list<string>  [optional]
    Additional Velocity CLI arguments appended after generated options.
  cluster.servers.*.port  port_policy  [required]  [Available managed]
    Mandatory port policy (`"inherit"`, `"auto"`, or `1..=65535`).
  restart_on[].exit_type  exit_matchers(crash|exit|killed_by_user|killed_by_kacco|any)  [optional]  [Available simple|backoff]
    Exit kind matcher or list of matchers (default: crash).
```

#### JSON

结构定义：

```ts
type ConfigSchemaOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  strict: boolean;
  fields: {
    path: string;
    field_type: string;
    required: boolean;
    required_for: string[] | null;
    read_only: boolean;
    shortcut: string | null;
    shortcut_short: string | null;
    enum_values: string[] | null;
    available_for: string[] | null;
    description: string;
  }[];
};
```

示例：

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "strict": true,
  "fields": [
    {
      "path": "proxy.port",
      "field_type": "u16",
      "required": false,
      "required_for": null,
      "read_only": false,
      "shortcut": "port",
      "shortcut_short": "p",
      "enum_values": null,
      "available_for": null,
      "description": "Velocity proxy listen port override."
    },
    {
      "path": "cluster.servers.*.port",
      "field_type": "port_policy",
      "required": true,
      "required_for": null,
      "read_only": false,
      "shortcut": null,
      "shortcut_short": null,
      "enum_values": null,
      "available_for": ["managed"],
      "description": "Mandatory port policy (`\"inherit\"`, `\"auto\"`, or `1..=65535`)."
    }
  ]
}
```

### 备注

- **动态文件**：`velocity.toml` 属于动态 TOML 配置（`strict: false`），接受任意合法 TOML 键。
- **数组表与多态变体字段**：
  - `[[restart_on]]` 规则数组项使用 `restart_on[].<field>` 路径，其中 `restart_on[].exit_type` 在 Velocity 节点上仅列出适用的 `crash|exit|killed_by_user|killed_by_kacco|any`；
  - 仅在特定变体或模式下生效的字段（如 `[entry]`、`[cluster.servers.*]`、`[[restart_on]]`）通过 `available_for`（Console 显示为 `[Available ...]`）标注；
  - 仅在可用变体子集中必填的字段（如 `entry.mainClass` 在 `class` 必填、`module` 可选）额外通过 `required_for`（Console 显示为 `[required: ...]`）标注；若在全部适用变体中均必填或均可选，则 `required_for` 为 `null`。

---

## `mcpm node config [CONF] path`

解析并输出 `node.toml` 或 `velocity.toml` 在 Host 上的物理路径及存在状态。

```text
mcpm node config [CONF] path
```

### 选项

仅使用公共选项 `-s`/`--server`、目标文件 `[CONF]` 与全局选项。

### 示例

```sh
# 获取 node.toml 的物理路径
vim "$(mcpm node config -s ./proxy path)"

# 获取 velocity.toml 路径与存在状态
mcpm node config -s ./proxy velocity path --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 仅输出单行纯路径；文件尚未存在时在 `stderr` 提示 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

`stdout` 输出单行物理路径：

```text
/srv/proxy/velocity.toml
```

当文件尚未存在时，`stderr` 附加单行提示：

```text
note: configuration file does not exist yet
```

#### JSON

结构定义：

```ts
type ConfigPathOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  exists: boolean;
};
```

示例：

```json
{
  "domain": "node",
  "target": "velocity",
  "file": "/srv/proxy/velocity.toml",
  "exists": false
}
```

### 备注

- **命令替换友好**：文件尚未存在时仍正常返回退出码 `0`，且 `stdout` 保持纯路径格式，便于脚本与编辑器直接引用。
