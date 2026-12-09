# 命令执行（`mcpm node exec`）

用于通过 Java 标准输入向运行中的 Velocity 节点非交互发送控制台命令。

本页命令同样支持通过顶层 `mcpm exec` 自动路由调用。

[English](../../docs/node/exec.md)

---

## `mcpm node exec`

向运行中的 Velocity 节点发送单条控制台命令。

```text
mcpm node exec [OPTIONS] [--] <COMMAND...>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-f`, `--force` | 允许在节点尚未到达 `Done` 阶段时发送命令 |
| `--command-id <ID>` | 显式幂等键（1–128 字节） |
| `<COMMAND...>` | 控制台命令，多个参数以空格拼接为一行 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看 Velocity 版本与插件信息
mcpm node exec -s ./proxy "velocity info"
mcpm exec -s ./proxy velocity plugins

# 通过集群路由向子服发送命令
mcpm exec -s @lobby "list"

# 携带幂等键并获取 JSON 结果
mcpm node exec -s ./proxy --command-id rel-001 "velocity reload" --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 在 `stderr` 输出投递提示（命令回显出现在节点日志中） |
| `json` | `--json` / `--format json` | 输出单个 JSON 结果对象 |

### 输出格式

#### Console

终端下在 `stderr` 输出：

```text
Sent via stdin (no synchronous output; inspect logs with `mcpm node logs`)
```

重定向（非终端）下在 `stderr` 输出：

```text
sent via stdin (no synchronous output)
```

#### JSON

结构定义：

```ts
type ExecResult = {
  run_id: string;
  domain: "node" | "server";
  command_id: string;
  command: string;
  status: "accepted" | "exited";
  channel: "stdin" | "rcon";
  outcome: "sent" | "completed" | "unknown";
  output: string | null; // stdin 投递时为 null
  diagnostic: string | null;
};
```

示例：

```json
{
  "run_id": "9a1b2c3d",
  "domain": "node",
  "command_id": "rel-001",
  "command": "velocity reload",
  "status": "accepted",
  "channel": "stdin",
  "outcome": "sent",
  "output": null,
  "diagnostic": null
}
```

### 备注

- **就绪要求**：默认要求节点处于 `Running · Done` 状态；传入 `-f`/`--force` 可在启动阶段发送。
- **命令内容**：命令按原样投递至 Velocity 控制台，需为单行且不超过 16 KiB。查看执行回显可使用 [`mcpm node logs`](logs.md) 或 [`mcpm node attach`](launch.md#mcpm-node-attach)。

---

## `mcpm node exec -i`

从标准输入逐行读取多条非空命令并按顺序串行投递至运行中的 Velocity 节点，遇到首个错误时停止执行。

```text
mcpm node exec [OPTIONS] -i
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-i`, `--stdin` | 从标准输入逐行读取非空命令执行，与 `<COMMAND...>`、`--command-id` 互斥 |
| `-f`, `--force` | 允许在节点尚未到达 `Done` 阶段时发送命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 通过管道批量发送多条命令
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i

# 以 NDJSON 流逐条获取回执
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 每条命令投递后在 `stderr` 输出一条提示 |
| `json` | `--json` / `--format json` | 每条命令执行后立即输出一行紧凑 NDJSON |

### 输出格式

#### Console

每条命令按序在 `stderr` 输出一条回执：

```text
sent via stdin (no synchronous output)
sent via stdin (no synchronous output)
```

#### JSON

每行输出一个 [`ExecResult`](#json) 对象（NDJSON）：

```json
{"run_id":"9a1b2c3d","domain":"node","command_id":"cmd-1","command":"velocity info","status":"accepted","channel":"stdin","outcome":"sent","output":null,"diagnostic":null}
```

```json
{"run_id":"9a1b2c3d","domain":"node","command_id":"cmd-2","command":"velocity plugins","status":"accepted","channel":"stdin","outcome":"sent","output":null,"diagnostic":null}
```

### 备注

- **空行与错误**：标准输入中的空白行自动跳过；任意一行投递失败时立即终止后续命令并返回非零退出码。
