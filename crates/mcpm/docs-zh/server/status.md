# 状态查询（`mcpm status`）

用于只读查询托管 Minecraft 服务端的生命周期状态、进程信息、游戏端口与 TCP 监听、RCON 连接状态以及活跃监听器数量。

对 Velocity 节点工作区执行 `mcpm status` 会自动路由至 [Velocity 节点状态](../node/status.md#mcpm-node-status)（支持集群拓扑视图与 [`-d`/`--dynamic`](../node/status.md#mcpm-node-status--d) 动态监控）。

[English](../../docs/server/status.md)

---

## `mcpm status`

查询 Minecraft 服务端当前的托管运行状态、计划游戏端口、RCON 端点与实际 TCP 监听情况。

```text
mcpm status [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COL>` | 选择单个 **TSV** 输出列，可重复传入 |
| `-d`, `--dynamic` | 开启持续轮询动态监控（仅适用于 Velocity 节点） |
| `--interval <DURATION>` | 动态监控轮询周期，需配合 `-d`（仅适用于 Velocity 节点） |
| `--no-graph` | 仅查询当前节点自身，跳过集群拓扑（仅适用于 Velocity 节点） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查询本机服务端状态
mcpm status ./server

# 以 TSV 输出并附带表头
mcpm status ./server --tsv --headers

# 仅提取 TSV 指定列
mcpm status ./server --tsv -H --columns state,stage,pid,rcon_status

# 输出 JSON
mcpm status ./server --json

# 查询 Remote 工作区或显式 SSH 远端服务端
mcpm status ./workspace
mcpm --ssh 'ssh user@host' status /srv/minecraft
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 终端下展示对齐状态块；重定向下输出键值对摘要 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出制表符分隔表格，支持 `-H` 与 `--columns` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
Running · Done
Server:    /srv/mc/survival
Run ID:    8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123
Origin:    direct
Process:   PID 48210 · up 2h 14m 35s
Game port: 25565 (properties) · listening 0.0.0.0:25565, [::]:25565
RCON:      localhost:25575 (default) · listening 127.0.0.1:25575 · connected
Channel:   rcon (policy: auto)
Listeners: 2
```

重定向下显式传入 `--console`：

```text
domain: server
state: running
stage: done
server: /srv/mc/survival
run_id: 8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123
origin: direct
pid: 48210
uptime_ms: 8075000
planned_port: 25565 (properties)
listen: 0.0.0.0:25565, [::]:25565
rcon: localhost:25575 (default, listen=127.0.0.1:25575, status=connected)
channel: rcon (policy=auto)
listeners: 2
```

#### TSV

全部可选列名（27 列，当前视图不适用的列输出空串）：

```text
parent_path  route  target_kind  target  domain  loader  state  stage  run_id  pid  uptime_ms
planned_port  port_source  planned_addr  routed_addr  listen  listening  java_listen
rcon_endpoint  rcon_listen  rcon_status  listeners  port_policy  on_stop  origin  flag  detail
```

单 Minecraft 服务端默认输出 15 列：

```text
target	state	stage	run_id	pid	uptime_ms	planned_port	port_source	listen	rcon_endpoint	rcon_listen	rcon_status	listeners	origin	detail
/srv/mc/survival	running	done	8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123	48210	8075000	25565	properties	0.0.0.0:25565,[::]:25565	localhost:25575	127.0.0.1:25575	connected	2	direct	
```

| 列名 | 说明 |
| --- | --- |
| `target` | 目标主机上的规范服务端路径 |
| `state` | `no_managed_run` / `running` / `stopping` / `killing` / `restarting` / `exited` |
| `stage` | `starting_or_unknown` / `generating_chunks` / `done` / `stopping` / `exited`，或空 |
| `run_id` | 托管运行 ID |
| `pid` | 当前 Java 进程 PID |
| `uptime_ms` | 运行时长（毫秒） |
| `planned_port` | 计划游戏端口号（`1`–`65535`） |
| `port_source` | 端口来源：`argument` 或 `properties` |
| `listen` | 匹配计划游戏端口的监听地址列表（逗号分隔） |
| `rcon_endpoint` | 已配置的 RCON 端点（`<host>:<port>`） |
| `rcon_listen` | 匹配 RCON 端点的监听地址列表（逗号分隔） |
| `rcon_status` | `connected` / `unavailable` / `unknown`，或空 |
| `listeners` | 活跃命令结果监听器数量 |
| `origin` | 启动来源（`direct` 或 `cluster:<route>@<parent>[#<parent_run_id>]`） |
| `detail` | 区块生成进度、自动重启倒计时或退出原因详情 |

#### JSON

结构定义（路由至 Velocity 集群时输出 `mode: "cluster"`，完整定义见 [`mcpm node status`](../node/status.md#json)）：

```ts
type StatusOutput = {
  mode: "single";
  domain: "server" | "node";
  server: string;
  managed: boolean;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage:
    | "starting_or_unknown"
    | "generating_chunks"
    | "done"
    | "stopping"
    | "exited"
    | null;
  chunk_progress: number | null; // generating_chunks 阶段为 0-100
  origin: Origin | null;
  channel: {
    communication: "auto" | "rcon" | "stdin";
    actual: "rcon" | "stdin";
  } | null;
  logs: {
    oldest: number;
    latest: number;
  } | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  live: {
    listeners: number;
    process: {
      pid: number;
      uptime_ms: number;
      planned_port: {
        port: number;
        source: "argument" | "properties";
      } | null;
      network_available: boolean;
      listen: string[];
      java_listen: string[];
      rcon: {
        config: "configured" | "disabled" | "invalid";
        host: string | null;
        port: number | null;
        default_port: boolean | null;
        listen: string[] | null;
        status: "connected" | "unavailable" | "unknown" | null;
      } | null;
    } | null;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};

type Origin = {
  kind: "direct" | "cluster";
  parent: string | null;
  parent_run_id: string | null;
  route: string | null;
};

type Restarting = {
  previous_exit: ExitReason;
  rule: string;
  attempt: number;
  delay_ms: number;
  remaining_ms: number;
};

type ExitReason = {
  kind: "exited" | "crashed" | "killed_by_kacco" | "killed_by_user";
  shell_code: number;
  exit_code: number | null;
  signal: number | null;
  crash_reports: {
    path: string;
    type: string | null;
    desc: string | null;
    time: string | null;
    error: string | null;
  }[];
};
```

示例：

```json
{
  "mode": "single",
  "domain": "server",
  "server": "/srv/mc/survival",
  "managed": true,
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "state": "running",
  "stage": "done",
  "chunk_progress": null,
  "origin": {
    "kind": "direct",
    "parent": null,
    "parent_run_id": null,
    "route": null
  },
  "channel": {
    "communication": "auto",
    "actual": "rcon"
  },
  "logs": {
    "oldest": 0,
    "latest": 1842
  },
  "restarting": null,
  "exit": null,
  "live": {
    "listeners": 2,
    "process": {
      "pid": 48210,
      "uptime_ms": 8075000,
      "planned_port": {
        "port": 25565,
        "source": "properties"
      },
      "network_available": true,
      "listen": ["0.0.0.0:25565", "[::]:25565"],
      "java_listen": ["0.0.0.0:25565", "[::]:25565", "127.0.0.1:25575"],
      "rcon": {
        "config": "configured",
        "host": "localhost",
        "port": 25575,
        "default_port": true,
        "listen": ["127.0.0.1:25575"],
        "status": "connected"
      }
    }
  },
  "remote": null
}
```

### 备注

- **六类托管状态**：`No managed run`、`Running`、`Stopping`、`Killing`、`Restarting`、`Exited` 均为正常查询结果，以退出码 `0` 返回；退出原因区分正常退出（`exited`）、异常崩溃（`crashed`，附带已检测崩溃报告）、由 mcpm 强制终止（`killed_by_kacco`）与外部终止（`killed_by_user`）。
- **计划游戏端口来源**：优先取启动参数（`conf.toml` 的 `server.port`、`-p` / `-O` 或附加 `--port`，记为 `argument`）；未指定时读取 Java 工作目录下 `server.properties` 的 `server-port`（记为 `properties`）。
- **RCON 与 TCP 监听观测**：RCON 配置在每次启动或自动重启时从 `server.properties` 读取；状态查询仅读取操作系统套接字表，不主动建立 RCON 连接。当计划端口未监听但 Java 进程监听了其他 TCP 端口时，Console 附带显示 `java listening <地址列表>`。
