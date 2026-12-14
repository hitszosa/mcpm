# 命令执行（`mcpm exec`）

用于在不进入交互控制台的情况下，向运行中的 Minecraft 服务端发送单条或批量控制台命令（支持 RCON 同步回执与 stdin 异步投递）。

对 Velocity 节点工作区执行 `mcpm exec` 会自动路由至 [Velocity 节点命令执行](../node/exec.md#mcpm-node-exec)。

[English](../../docs/server/exec.md)

---

## `mcpm exec`

向运行中的 Minecraft 服务端发送单条控制台命令。

```text
mcpm exec [OPTIONS] [--] <COMMAND...>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-r`, `--require-rcon` | 要求通过 RCON 执行；RCON 不可用时返回错误，不降级至 stdin |
| `-f`, `--force` | 允许在服务端尚未到达 `Done` 阶段时发送命令 |
| `--command-id <ID>` | 显式幂等键（1–128 字节）；省略时自动生成 UUID |
| `<COMMAND...>` | 控制台命令，多个参数以单个空格拼接为一行 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查询在线玩家
mcpm exec -s ./server "list"

# 要求通过 RCON 执行游戏规则修改
mcpm exec -s ./server -r "gamerule keepInventory true"

# 命令包含以 - 开头的参数（如负坐标）时使用 -- 分隔
mcpm exec -s ./server -- tp Steve -10 64 -20

# 指定幂等键并输出 JSON
mcpm exec -s ./server -r --command-id save-001 "save-all" --json

# 向远端服务端发送命令
mcpm --ssh 'ssh user@host' exec -s /srv/minecraft -r "list"
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | RCON 有响应时输出至 `stdout`；空响应、stdin 投递提示与附加诊断输出至 `stderr` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

通过 RCON 成功并有响应时，在 `stdout` 输出清洗后的文本：

```text
There are 0 of a max of 20 players online:
```

RCON 返回空响应时，在 `stderr` 输出：

```text
Command completed (no output)
```

通过 stdin 异步投递时，终端在 `stderr` 输出：

```text
Sent via stdin (no synchronous output; inspect logs with `mcpm logs`)
```

重定向（非终端）下通过 stdin 投递时，在 `stderr` 输出：

```text
sent via stdin (no synchronous output)
```

#### JSON

结构定义：

```ts
type ExecResult = {
  run_id: string;
  domain: "server" | "node";
  command_id: string;
  command: string;
  status: "accepted" | "exited";
  channel: "rcon" | "stdin";
  outcome: "completed" | "sent" | "unknown";
  output: string | null; // RCON 同步返回正文；stdin 投递时为 null
  diagnostic: string | null; // 通道降级等附加说明；无则为 null
};
```

示例：

```json
{
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "domain": "server",
  "command_id": "save-001",
  "command": "list",
  "status": "accepted",
  "channel": "rcon",
  "outcome": "completed",
  "output": "There are 0 of a max of 20 players online:",
  "diagnostic": null
}
```

### 备注

- **就绪要求与通道**：默认要求服务端处于 `Running · Done` 状态（`-f` 可覆盖）；实例已退出时返回错误。仅发送服务端命令，不解析 `@stop`/`@detach` 等交互内置指令（启停请使用 [`mcpm stop` / `mcpm kill`](control.md)）。
- **单行与长度限制**：命令按单行转发，最大 16 KiB。
- **跨进程幂等**：同一次运行内使用相同的 `--command-id` 与相同命令文本重试时，返回已记录的结果而不重复执行；相同 ID 搭配不同命令文本时返回错误。

---

## `mcpm exec -i`

从标准输入逐行读取多条非空命令并按顺序串行执行，遇到首个错误时停止。

```text
mcpm exec [OPTIONS] -i
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-i`, `--stdin` | 从标准输入逐行读取非空命令串行执行，与 `<COMMAND...>`、`--command-id` 互斥 |
| `-r`, `--require-rcon` | 要求每条命令均通过 RCON 执行 |
| `-f`, `--force` | 允许在服务端尚未到达 `Done` 阶段时发送命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 通过管道顺序执行多条 RCON 命令
printf 'say Maintenance soon\nsave-all\n' | mcpm exec -s ./server -r -i

# 以 NDJSON 流逐条获取回执
printf 'list\nsave-all\n' | mcpm exec -s ./server -r -i --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐条按单命令规则输出响应或投递提示 |
| `json` | `--json` / `--format json` | 每条命令完成后立即输出一行紧凑 NDJSON |

### 输出格式

#### Console

按输入顺序逐条输出每条命令的 RCON 响应（或 `stderr` 投递提示）：

```text
There are 0 of a max of 20 players online:
Saved the game
```

#### JSON

与 [`mcpm exec`](#json) 使用相同的 `ExecResult` 结构，每条命令输出一行紧凑 NDJSON：

```json
{"run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","command_id":"cmd-1","command":"list","status":"accepted","channel":"rcon","outcome":"completed","output":"There are 0 of a max of 20 players online:","diagnostic":null}
```

```json
{"run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","command_id":"cmd-2","command":"save-all","status":"accepted","channel":"rcon","outcome":"completed","output":"Saved the game","diagnostic":null}
```

### 备注

- **空行与错误中止**：标准输入中的空白行自动跳过；任意一条命令失败时立即中止后续执行并返回退出码 `1`。
