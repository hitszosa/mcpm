# 日志查看（`mcpm node logs`）

用于只读查看 Velocity 代理的控制台输出快照或实时跟随最新日志，支持读取最近一次已退出运行的留存日志与按字节游标续读。

本页命令同样支持通过顶层 `mcpm logs` 自动路由调用。

[English](../../docs/node/logs.md)

---

## `mcpm node logs`

输出 Velocity 节点当前运行（或最近一次已退出运行）的留存日志快照并退出。

```text
mcpm node logs [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-n`, `--lines <LINES>` | 尾部逻辑行数（默认 `100`），与 `-a`、`--since-cursor` 互斥 |
| `-a`, `--all` | 输出全部留存日志（stdout 与 stderr 各最多 1 MiB），与 `-n`、`--since-cursor` 互斥 |
| `--source <SOURCE>` | 流来源过滤：`all`（默认）、`stdout` 或 `stderr` |
| `--since-cursor <SEQ>` | 仅输出字节游标 `SEQ` 及之后的新增日志，与 `-n`、`-a` 互斥 |
| `--print-cursor` | 在 Console 模式下结束时向 `stderr` 输出最终游标与运行 ID |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看最近 100 行日志
mcpm node logs ./proxy

# 查看最近 50 行并打印最终游标
mcpm node logs ./proxy -n 50 --print-cursor

# 从指定游标续读全部新增日志
mcpm node logs ./proxy --since-cursor 1024

# 仅查看 Java stderr 输出
mcpm node logs ./proxy --source stderr

# 输出 JSON 日志快照
mcpm node logs ./proxy -n 20 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐行输出日志，`stderr` 来源行带 `[java stderr] ` 前缀 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

`stdout` 逐行输出日志（Java `stderr` 行前加 `[java stderr] `）：

```text
[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...
[12:00:01 INFO]: Listening on /[0:0:0:0:0:0:0:0]:25577
[12:00:01 INFO]: Done (0.52s)!
[java stderr] WARNING: A restricted method in java.lang.System has been called
```

配合 `--print-cursor` 时，在 `stderr` 附加游标行（终端下为 `Cursor: 320 (run 9a1b2c3d)`，重定向下为 `cursor=320	run_id=9a1b2c3d`）。

#### JSON

结构定义：

```ts
type LogsSnapshotOutput = {
  run_id: string;
  domain: "node" | "server";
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
  "run_id": "9a1b2c3d",
  "domain": "node",
  "server": "/srv/proxy",
  "source_filter": "all",
  "oldest_cursor": 0,
  "latest_cursor": 320,
  "cursor": 320,
  "gaps": [],
  "entries": [
    {
      "seq": 0,
      "source": "stdout",
      "text": "[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...",
      "terminated": true
    },
    {
      "seq": 280,
      "source": "stdout",
      "text": "[12:00:01 INFO]: Done (0.52s)!",
      "terminated": true
    }
  ]
}
```

### 备注

- **留存上限**：托管日志缓冲区为 `stdout` 与 `stderr` 各保留最近 1 MiB；游标落后于最旧留存位置时会报告 `gap`。
- **查看已退出运行**：节点退出后仍可读取最近一次托管运行的留存日志。

---

## `mcpm node logs -f`

持续跟随运行中 Velocity 节点的实时控制台输出，直至 Java 进程退出或用户按下 `Ctrl+C`。

```text
mcpm node logs -f [OPTIONS] [PATH]
```

### 选项

支持 [`mcpm node logs`](#选项) 的全部过滤与游标选项，并开启 `-f`/`--follow`：

| 选项 | 说明 |
| --- | --- |
| `-f`, `--follow` | 持续跟随实时日志输出 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 实时跟随最近 100 行及后续新增日志
mcpm node logs ./proxy -f

# 从上次记录的游标开始持续跟随
mcpm node logs ./proxy -f --since-cursor 320

# 以 NDJSON 事件流实时跟随
mcpm node logs ./proxy -f --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 持续实时流式输出日志行 |
| `json` | `--json` / `--format json` | 每行输出一个紧凑 NDJSON 事件 |

### 输出格式

#### Console

持续输出实时日志行（格式同 [`mcpm node logs` · Console](#console)）。发生留存空洞时在 `stderr` 输出 `output gap <from>..<to> (retention exceeded)`；结束时如传入 `--print-cursor`，在 `stderr` 输出最终游标。

#### JSON

结构定义（每行一个紧凑 NDJSON 事件）：

```ts
type LogsEvent =
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "gap"; from: number; to: number }
  | { event: "end"; run_id: string; domain: "node" | "server"; cursor: number; finished: boolean; interrupted: boolean };
```

示例：

```json
{"event":"log","seq":280,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

```json
{"event":"gap","from":1024,"to":4096}
```

```json
{"event":"end","run_id":"9a1b2c3d","domain":"node","cursor":5120,"finished":false,"interrupted":true}
```

### 备注

- **客户端断开**：按 `Ctrl+C` 时客户端以退出码 `130` 退出，Velocity 代理继续在后台运行。
