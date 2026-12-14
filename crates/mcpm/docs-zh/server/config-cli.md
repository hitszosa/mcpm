# 命令行配置管理（`mcpm config`）

用于从命令行查看、读取、原子修改、合并补丁、校验和查询工作区配置文件。对 Velocity 节点工作区执行 `mcpm config` 会自动路由至 Velocity 配置目标（亦可直接使用 [`mcpm node config`](../node/config-cli.md)）。

```text
mcpm config [OPTIONS] [CONF] [COMMAND]
```

[English](../../docs/server/config-cli.md)

## 公共参数

### 目标工作区

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 目标服务端或节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |

### 目标文件 `[CONF]`

省略 `[CONF]` 时默认指向 `conf`；省略 `[COMMAND]` 时默认执行 `show`。

| `[CONF]` 值 | 别名 | Server 对应文件 | Node 对应文件 |
| --- | --- | --- | --- |
| `conf` | `default` | `conf.toml`（严格 Schema 校验） | `node.toml`（严格 Schema 校验） |
| `launch` | — | `launch.toml`（严格 Schema 校验） | 仅适用于 Server |
| `server` | `properties` | 工作目录下的 `server.properties`（动态键值） | 仅适用于 Server |
| `velocity` | — | 仅适用于 Node | 工作目录下的 `velocity.toml`（动态 TOML） |

全局选项见 [总览](../README.md)。

---

## `mcpm config [CONF] show`

按结构化视图展示整份配置文件（别名 `view`；省略子命令时默认执行）。

```text
mcpm config [CONF] [show] [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--show-secrets` | 展示敏感字段明文（例如 `server.properties` 中的 `rcon.password`，默认脱敏） |
| `-H`, `--headers` | 在 **TSV** 模式首行输出表头 |
| `--columns <COLS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COL>` | 选择单个 **TSV** 输出列，可重复传入 |

### 示例

```sh
# 查看 conf.toml（省略 show）
mcpm config

# 查看 server.properties 并以带表头的 TSV 输出
mcpm config server show --tsv -H

# 仅提取 TSV 中的 key 与 value 列
mcpm config server show --tsv -H --columns key,value

# 展示含 rcon.password 明文的 server.properties
mcpm config server show --show-secrets

# 输出 launch.toml 的 JSON 对象
mcpm config launch show --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按节与声明顺序展示配置键值 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出 4 列叶节点 TSV，支持 `-H` 与 `--columns` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
conf.toml at /srv/mc/survival/conf.toml
  version = 1
  [java]
    executable = "java"
  [jvm.heap]
    initial = "1G"
    maximum = "4G"
  [server]
    port = 25565
    nogui = true
```

#### TSV

按声明顺序输出每个叶节点，默认 4 列：

```text
key	value_type	value	redacted
version	integer	1	false
java.executable	string	java	false
jvm.heap.initial	string	1G	false
jvm.heap.maximum	string	4G	false
server.port	integer	25565	false
server.nogui	boolean	true	false
```

| 列名 | 说明 |
| --- | --- |
| `key` | 规范键路径（TOML 含点键段自动加引号；`server.properties` 为字面键名） |
| `value_type` | `string` / `integer` / `float` / `boolean` / `datetime` / `array` / `table` / `array_of_tables` |
| `value` | 标量输出原文本，数组与数组表输出单行 JSON，脱敏项为 `<redacted>` |
| `redacted` | `true` 或 `false` |

#### JSON

结构定义：

```ts
type ConfigShowOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  data: Record<string, unknown>;
  raw: string | null; // 不带 --raw-file 时为 null
  secrets_redacted: string[];
};
```

示例：

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "data": {
    "version": 1,
    "server": {
      "port": 25565,
      "nogui": true
    }
  },
  "raw": null,
  "secrets_redacted": []
}
```

### 备注

- **空表与敏感字段**：Console 与 JSON 保留显式空表；TSV 仅对叶节点产出数据行（0 行数据时传 `-H` 仍输出表头）。`server.properties` 的 `rcon.password` 默认脱敏为 `<redacted>`，传入 `--show-secrets` 可查看明文。

---

## `mcpm config [CONF] show --raw-file`

直接输出目标配置文件在磁盘上的原始文本内容，便于备份、比对或管道传输。

```text
mcpm config [CONF] show --raw-file [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--raw-file` | 直接输出配置文件磁盘原文 |
| `--show-secrets` | 展示敏感字段明文（未传入时 `server.properties` 中的 `rcon.password` 值段显示为 `<redacted>`） |

### 示例

```sh
# 导出 conf.toml 原文到备份文件
mcpm config show --raw-file > conf.bak.toml

# 导出含明文凭据的 server.properties
mcpm config server show --raw-file --show-secrets > server.bak.properties

# 以 JSON 获取配置树与磁盘原文
mcpm config show --raw-file --json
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

[jvm.heap]
initial = "1G"
maximum = "4G"

[server]
port = 25565
nogui = true
```

#### JSON

与 [`show`](#json) 使用相同的 `ConfigShowOutput` 结构，其中 `raw` 为磁盘原文字符串：

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "data": {
    "version": 1,
    "server": {
      "port": 25565,
      "nogui": true
    }
  },
  "raw": "version = 1\n\n[server]\nport = 25565\nnogui = true\n",
  "secrets_redacted": []
}
```

### 备注

- **适用场景**：适合原样导出含注释的配置文件；需要逐键提取或筛选列时使用不带 `--raw-file` 的 `show` 或 `get`。

---

## `mcpm config [CONF] get`

按完整键路径、快捷名或字面键名精确读取一个或多个配置项。

```text
mcpm config [CONF] get [OPTIONS] [KEY...]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[KEY...]` | 要读取的键列表，未传 `-i` 时必填 |
| `-i`, `--stdin` | 从标准输入逐行读取键名（跳过空行） |
| `--default <VALUE>` | 键缺失时返回的回退字符串值 |

### 示例

```sh
# 通过快捷名与完整路径读取 conf.toml 字段
mcpm config get port jvm.heap.maximum

# 读取 server.properties 多个键（显式点查 rcon.password 直接返回明文）
mcpm config server get online-mode rcon.password

# 键缺失时提供默认值
mcpm config server get motd --default "A Minecraft Server"

# 从标准输入批量读取并输出 JSON
printf 'server.port\njvm.gc.collector\n' | mcpm config get -i --json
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
server.port = 25565
jvm.heap.maximum = "4G"
```

```text
motd = "A Minecraft Server" (default)
```

#### JSON

结构定义：

```ts
type ConfigGetOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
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
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "entries": [
    {
      "query": "port",
      "key": "server.port",
      "value_type": "integer",
      "value": 25565,
      "default_used": false
    }
  ]
}
```

### 备注

- **缺失键处理**：未传入 `--default` 且任意查询键不存在时，向 `stderr` 报告缺失键并以退出码 `1` 退出。
- **键名规则**：TOML 键遵循标准点分语法，含点键段加引号（如 `process.environment."JAVA.OPTS"`）；`server.properties` 整串按字面键名处理（如 `rcon.password`），点查时仅解码请求到的键。

---

## `mcpm config [CONF] set`

原子设置、追加或移除一个或多个配置键，校验通过后落盘并保留原文件注释、排版与权限。

```text
mcpm config [CONF] set [OPTIONS] <EXPR>...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<EXPR>...` | 赋值表达式：`KEY=VALUE`（赋值或整体替换）、`KEY+=VALUE`（列表追加）或 `KEY-=VALUE`（列表移除） |
| `--type <TYPE>` | 值类型：`auto`（默认）、`string`、`int`、`float`、`bool`、`toml`、`json`（`server.properties` 仅使用 `auto`） |
| `--create` | 外部配置文件（`server.properties` 或 `velocity.toml`）尚未存在时先创建 |
| `-f`, `--force` | 覆写安全保护（如修改受 `[cluster]` 托管的 `velocity.toml` 路由） |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |
| `--show-secrets` | 在变更记录中展示敏感字段明文 |

### 示例

```sh
# 修改 conf.toml 端口与最大堆内存
mcpm config set port=25566 jvm.heap.maximum=4G

# 向 JVM 附加参数列表追加或移除项
mcpm config set jvm.extraArguments+=-XX:+AlwaysPreTouch
mcpm config set jvm.extraArguments-=-XX:+AlwaysPreTouch

# 修改 launch.toml 入口配置
mcpm config launch set 'entry={type = "jar", path = "paper.jar"}'

# 若 server.properties 不存在则先创建并写入配置
mcpm config server set online-mode=false max-players=50 --create

# 预览修改并输出 JSON
mcpm config set port=25567 --dry-run --json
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
Updated conf.toml at /srv/mc/survival/conf.toml
  ~ server.port: 25565 -> 25566
  ~ jvm.heap.maximum: "2G" -> "4G"
```

服务端正在运行且产生实际写入时，`stderr` 附加提示：

```text
note: Minecraft server is currently running; restart it (or reload if supported) for changes to take effect.
```

#### JSON

结构定义：

```ts
type ConfigMutateOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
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
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "set",
      "before": 25565,
      "after": 25566,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **校验与权限**：`conf.toml` 与 `launch.toml` 修改后执行完整联合校验，校验失败时原文件保持不变。向 `server.properties` 写入非空 `rcon.password` 时，Unix 平台自动将文件权限设为 `0o600`。
- **类型解析**：内置强类型 TOML（`conf.toml`、`launch.toml`、`node.toml`）按字段 Schema 自动绑定类型；`velocity.toml` 在 `--type auto` 下优先沿用已有键类型，新建键识别布尔、数字、数组/内联表与引号字符串，其余保持字符串。

---

## `mcpm config [CONF] unset`

原子删除一个或多个配置键（别名 `del`、`rm`），同时保留显式书写的 `[section]` 表头。

```text
mcpm config [CONF] unset [OPTIONS] [KEY...]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[KEY...]` | 待删除的键列表，未传 `-i` 时必填 |
| `-i`, `--stdin` | 从标准输入逐行读取键名（跳过空行） |
| `-f`, `--force` | 覆写安全保护 |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |

### 示例

```sh
# 删除 conf.toml 中的端口覆盖
mcpm config unset server.port

# 预览删除 server.properties 中的 motd
mcpm config server rm motd --dry-run

# 从标准输入批量删除键
printf 'jvm.heap.initial\njvm.heap.maximum\n' | mcpm config unset -i
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出变更摘要与 `- <key> (was <value>)` 明细 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Updated conf.toml at /srv/mc/survival/conf.toml
  - server.port (was 25566)
```

#### JSON

与 [`set`](#json-3) 使用相同的 `ConfigMutateOutput` 结构：

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "unset",
      "before": 25566,
      "after": null,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **幂等删除**：目标键不存在时以退出码 `0` 返回，输出 `No changes to ...`（JSON 中 `changed: false`）。要移除整张子表时直接对子表路径执行 `unset`。

---

## `mcpm config [CONF] patch`

按标准 **RFC 7396 JSON Merge Patch** 原子合并配置变更：嵌套对象递归合并、`null` 删除对应键、标量与数组整体替换。

```text
mcpm config [CONF] patch [OPTIONS] ([PATCH] | --file <PATH> | -i | --stdin)
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATCH]` | 内联 JSON Merge Patch 对象字符串，与 `--file`、`-i` 互斥 |
| `--file <PATH>` | 从本机文件读取 JSON Merge Patch 对象，与 `[PATCH]`、`-i` 互斥 |
| `-i`, `--stdin` | 从标准输入读取 JSON Merge Patch 对象，与 `[PATCH]`、`--file` 互斥 |
| `--create` | 外部配置文件尚未存在时先创建 |
| `-f`, `--force` | 覆写安全保护 |
| `--dry-run` | 仅校验并预览变更，不写入磁盘 |
| `--show-secrets` | 在变更记录中展示敏感字段明文 |

### 示例

```sh
# 内联合并修改端口与最大堆内存
mcpm config patch '{"server":{"port":25570},"jvm":{"heap":{"maximum":"6G"}}}'

# 从文件合并补丁并预览变更
mcpm config patch --file ./tuning.json --dry-run

# 通过标准输入修改 server.properties 并删除 rcon.password
echo '{"motd":"Welcome","rcon.password":null}' | mcpm config server patch -i --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出变更摘要与差异，`stderr` 输出运行中提示与告警 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Updated conf.toml at /srv/mc/survival/conf.toml
  ~ server.port: 25565 -> 25570
  ~ jvm.heap.maximum: "4G" -> "6G"
```

#### JSON

与 [`set`](#json-3) 使用相同的 `ConfigMutateOutput` 结构：

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "set",
      "before": 25565,
      "after": 25570,
      "redacted": false
    },
    {
      "key": "jvm.heap.maximum",
      "op": "set",
      "before": "4G",
      "after": "6G",
      "redacted": false
    }
  ],
  "warnings": []
}
```

### 备注

- **`server.properties` 补丁结构**：仅接受扁平 JSON Object（值类型为字符串或 `null`）。
- **原子写入**：整个补丁校验通过后一次性落盘，校验失败时原文件保持不变。

---

## `mcpm config [CONF] validate`

只读校验单个配置文件，或通过 `--all` 一次性校验当前工作区的全部配置文件（别名 `check`）。

```text
mcpm config [CONF] validate [--all]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--all` | 一次校验工作区全部配置文件（Server：`conf.toml`、`launch.toml`、`server.properties`；Node：`node.toml`、`velocity.toml`） |

### 示例

```sh
# 校验 conf.toml
mcpm config validate

# 一次校验全部服务端配置文件
mcpm config validate --all

# 以 JSON 输出 server.properties 校验结果
mcpm config server check --json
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
✓ conf.toml          valid    /srv/mc/survival/conf.toml
✓ launch.toml        valid    /srv/mc/survival/launch.toml
- server.properties  missing  /srv/mc/survival/server.properties
```

重定向（非终端）下使用 `[OK]` / `[MISSING]` / `[INVALID]` 标签：

```text
[OK] conf.toml  /srv/mc/survival/conf.toml
[OK] launch.toml  /srv/mc/survival/launch.toml
[MISSING] server.properties  /srv/mc/survival/server.properties
```

#### JSON

结构定义：

```ts
type ConfigValidateOutput = {
  domain: "server" | "node";
  valid: boolean;
  files: {
    target: "conf" | "launch" | "server" | "velocity";
    file: string | null; // 当依赖的 launch.toml / node.toml 无法解析路径时为 null
    exists: boolean | null; // 路径无法解析或无法访问时为 null
    valid: boolean;
    errors: string[];
  }[];
};
```

示例：

```json
{
  "domain": "server",
  "valid": true,
  "files": [
    {
      "target": "conf",
      "file": "/srv/mc/survival/conf.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "launch",
      "file": "/srv/mc/survival/launch.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "server",
      "file": "/srv/mc/survival/server.properties",
      "exists": false,
      "valid": true,
      "errors": []
    }
  ]
}
```

### 备注

- **可选外部文件状态**：使用 `--all` 时，尚未生成的 `server.properties` 或 `velocity.toml` 记为 `exists: false, valid: true`；显式单文件校验且文件不存在时报告为无效。
- **失败退出码**：存在非法配置时输出完整校验报告并以退出码 `1` 退出。

---

## `mcpm config [CONF] schema`

查询目标配置文件的已知字段路径、类型、枚举/自定义可选值、必选/只读/变体可用性标记与快捷名（别名 `fields`）。

```text
mcpm config [CONF] schema [PREFIX]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PREFIX]` | 可选字段路径前缀、数组表项路径（如 `restart_on`、`restart_on[]`、`restart_on[].delay`）、动态映射路径或快捷名过滤（如 `jvm`、`server`、`entry`） |

### 示例

```sh
# 列出 conf.toml 全部字段定义
mcpm config schema

# 仅查看 jvm 下属字段
mcpm config schema jvm

# 查看 [[restart_on]] 自动重启规则的全部项字段及其适用模式
mcpm config schema restart_on

# 以 JSON 导出 launch.toml 的字段 Schema
mcpm config launch fields --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示字段名、类型、必选/条件必选/可选/只读标记、`[Available ...]` 适用变体、快捷名与说明 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

```text
Schema for conf.toml (strict)
  server.port  u16  [optional]  (port, p)
    Server listen port override.
  server.nogui  boolean  [optional]
    Pass nogui to suppress the server GUI window.
  restart_on  array_of_tables  [optional]
    Auto-restart policy rules evaluated when the process exits.
  restart_on[].exit_type  exit_matchers(crash|watchdog|other_crash|exit|killed_by_user|killed_by_kacco|any)  [optional]  [Available simple|backoff]
    Exit kind matcher or list of matchers (default: crash).
  restart_on[].condition  string  [required]  [Available custom]
    CEL boolean expression evaluated on process exit.
```

对于按变体区分是否必填的字段（例如 `launch.toml` 中的 `entry.mainClass`），标注为 `[required: class]  [Available class|module]`。

#### JSON

结构定义：

```ts
type ConfigSchemaOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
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
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "strict": true,
  "fields": [
    {
      "path": "server.port",
      "field_type": "u16",
      "required": false,
      "required_for": null,
      "read_only": false,
      "shortcut": "port",
      "shortcut_short": "p",
      "enum_values": null,
      "available_for": null,
      "description": "Server listen port override."
    },
    {
      "path": "restart_on[].condition",
      "field_type": "string",
      "required": true,
      "required_for": null,
      "read_only": false,
      "shortcut": null,
      "shortcut_short": null,
      "enum_values": null,
      "available_for": ["custom"],
      "description": "CEL boolean expression evaluated on process exit."
    }
  ]
}
```

### 备注

- **严格与动态 Schema**：`conf.toml`、`launch.toml` 与 `node.toml` 为严格 Schema（`strict: true`）；`server.properties` 与 `velocity.toml` 为动态 Schema（`strict: false`），接受任意合法键名。
- **数组表与多态变体字段**：
  - `[[restart_on]]` 规则数组项在路径中以 `restart_on[].<field>` 表示；
  - 仅在特定类型或模式下生效的字段通过 `available_for`（Console 显示为 `[Available <type1>|<type2>]`）标注；
  - 在多变体中仅对部分变体必填的字段通过 `required_for`（Console 显示为 `[required: <type>]`）标注。

---

## `mcpm config [CONF] path`

解析并输出目标配置文件在目标主机上的物理路径及存在状态。

```text
mcpm config [CONF] path
```

### 选项

仅使用公共选项 `-s`/`--server`、目标文件 `[CONF]` 与全局选项。

### 示例

```sh
# 获取 conf.toml 物理路径并打开编辑
vim "$(mcpm config path)"

# 获取 server.properties 路径与存在状态
mcpm config server path --json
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
/srv/mc/survival/server.properties
```

当文件尚未存在时，`stderr` 附加单行提示：

```text
note: configuration file does not exist yet
```

#### JSON

结构定义：

```ts
type ConfigPathOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  exists: boolean;
};
```

示例：

```json
{
  "domain": "server",
  "target": "server",
  "file": "/srv/mc/survival/server.properties",
  "exists": false
}
```

### 备注

- **命令替换友好**：文件尚未存在时仍返回退出码 `0`，且 `stdout` 保持纯路径格式，便于脚本与编辑器直接引用。
