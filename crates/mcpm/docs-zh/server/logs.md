# 日志查看（`mcpm logs`）

用于只读查看托管 Minecraft 服务端的控制台输出快照或实时跟随最新日志，支持读取最近一次已退出运行的留存日志与按字节游标增量续读。

对 Velocity 节点工作区执行 `mcpm logs` 会自动路由至 [Velocity 节点日志](../node/logs.md#mcpm-node-logs)。

[English](../../docs/server/logs.md)

---

## `mcpm logs`

输出 Minecraft 服务端当前运行（或最近一次已退出运行）的留存日志快照并退出。

```text
mcpm logs [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-n`, `--lines <LINES>` | 尾部逻辑行数（默认 `100`），与 `-a`、`--since-cursor` 互斥 |
| `-a`, `--all` | 输出全部留存日志（stdout 与 stderr 各最多 1 MiB），与 `-n`、`--since-cursor` 互斥 |
| `--source <SOURCE>` | 流来源过滤：`all`（默认）、`stdout` 或 `stderr` |
| `--since-cursor <SEQ>` | 仅输出字节游标 `SEQ` 及之后的新增日志，与 `-n`、`-a` 互斥 |
| `--print-cursor` | 在 Console 模式下结束时向 `stderr` 输出最终字节游标与运行 ID |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看最近 100 行日志
mcpm logs ./server

# 查看最近 50 行并打印最终游标
mcpm logs ./server -n 50 --print-cursor

# 从指定游标续读全部新增日志
mcpm logs ./server --since-cursor 1048576 --print-cursor

# 仅查看 Java stderr 输出
mcpm logs ./server -a --source stderr

# 输出 JSON 日志快照
mcpm logs ./server -n 20 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐行输出日志，`stderr` 来源行带 `[java stderr] ` 前缀 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

`stdout` 逐行输出清洗后的日志（Java `stderr` 行前加 `[java stderr] `）：

```text
[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4
[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type "help"
[java stderr] WARNING: A restricted method in java.lang.System has been called
```

配合 `--print-cursor` 时，在 `stderr` 附加游标行（终端下为 `Cursor: 1842 (run 8f3c1e2a)`，重定向下为 `cursor=1842	run_id=8f3c1e2a`）。

#### JSON

结构定义：

```ts
type LogsSnapshotOutput = {
  run_id: string;
  domain: "server" | "node";
  server: string;
  source_filter: "all" | "stdout" | "stderr";
  oldest_cursor: number;
  latest_cursor: number;
  cursor: number;
  gaps: {
    from: number;
    to: number;
  }[];
  entries: {
    seq: number;
    source: "stdout" | "stderr";
    text: string;
    terminated: boolean;
  }[];
};
```

示例：

```json
{
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "domain": "server",
  "server": "/srv/mc/survival",
  "source_filter": "all",
  "oldest_cursor": 0,
  "latest_cursor": 1842,
  "cursor": 1842,
  "gaps": [],
  "entries": [
    {
      "seq": 0,
      "source": "stdout",
      "text": "[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4",
      "terminated": true
    },
    {
      "seq": 1768,
      "source": "stdout",
      "text": "[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"",
      "terminated": true
    }
  ]
}
```

### 备注

- **留存缓冲与空洞**：托管日志缓冲为 `stdout` 与 `stderr` 各保留最近 1 MiB；若 `--since-cursor` 落后于最早留存位置，会在 Console 的 `stderr` 或 JSON 的 `gaps` 字段报告缺失区间；若游标超出当前最新位置则返回错误。
- **查看已退出运行**：服务端退出后仍可读取最近一次托管运行的留存日志。

---

## `mcpm logs -f`

持续跟随运行中 Minecraft 服务端的实时控制台输出，直至 Java 进程退出或用户按下 `Ctrl+C`。

```text
mcpm logs -f [OPTIONS] [PATH]
```

### 选项

支持 [`mcpm logs`](#选项) 的全部过滤与游标选项，并开启 `-f`/`--follow`：

| 选项 | 说明 |
| --- | --- |
| `-f`, `--follow` | 持续跟随实时日志输出 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 实时跟随最近 100 行及后续新增日志
mcpm logs ./server -f

# 从最近 50 行开始实时跟随
mcpm logs ./server -n 50 -f

# 从上次记录的游标开始持续跟随
mcpm logs ./server -f --since-cursor 1842

# 以 NDJSON 事件流实时跟随远端服务端日志
mcpm --ssh 'ssh user@host' logs /srv/minecraft -f --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 持续实时流式输出日志行 |
| `json` | `--json` / `--format json` | 每行输出一个紧凑 NDJSON 事件 |

### 输出格式

#### Console

持续输出实时日志行（格式同 [`mcpm logs` · Console](#console)）。发生留存空洞时在 `stderr` 输出 `output gap <from>..<to> (retention exceeded)`；结束时如传入 `--print-cursor`，在 `stderr` 输出最终游标。

#### JSON

结构定义（每行一个紧凑 NDJSON 事件）：

```ts
type LogsEvent =
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "gap"; from: number; to: number }
  | { event: "end"; run_id: string; domain: "server" | "node"; cursor: number; finished: boolean; interrupted: boolean };
```

示例：

```json
{"event":"log","seq":1768,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

```json
{"event":"gap","from":1024,"to":4096}
```

```json
{"event":"end","run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","cursor":5120,"finished":false,"interrupted":true}
```

### 备注

- **已退出实例与中断退出**：对已退出实例执行 `-f` 时，输出完留存日志后正常返回退出码 `0`。跟随期间按 `Ctrl+C` 时客户端以退出码 `130` 退出（JSON 模式下先输出 `interrupted: true` 的 `end` 事件），不影响运行中的服务端。
