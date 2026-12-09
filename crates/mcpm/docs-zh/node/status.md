# 状态监控（`mcpm node status`）

用于只读查询 Velocity 节点运行状态、代理端口与 TCP 监听、集群拓扑结构，以及开启持续刷新的实时动态监控。

本页命令同样支持通过顶层 `mcpm status` 自动路由调用。

[English](../../docs/node/status.md)

---

## `mcpm node status`

查询 Velocity 节点当前的生命周期状态、进程信息、计划代理端口、TCP 监听地址与活跃监听器数量；配置 `[cluster]` 时同时遍历并展示集群实时拓扑。

```text
mcpm node status [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `--no-graph` | 仅查询当前节点自身，不遍历 `[cluster]` 拓扑 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COL>` | 选择单个 **TSV** 输出列，可重复传入 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查询节点与集群拓扑状态
mcpm node status ./proxy

# 仅查询根代理自身（跳过集群拓扑）
mcpm node status ./proxy --no-graph

# 以 TSV 格式输出并携带表头
mcpm node status ./proxy --tsv --headers

# 仅提取 TSV 指定列
mcpm node status ./proxy --tsv -H --columns route,state,stage,planned_addr,flag

# 输出 JSON
mcpm node status ./proxy --json

# 查询远端节点状态
mcpm --ssh 'ssh user@host' node status /srv/velocity
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 终端下展示彩色摘要与 `Root:` 拓扑树；重定向下输出键值对与缩进列表 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出制表符分隔表格，支持 `-H` 与 `--columns` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（按 `mode` 区分单实例或集群） |

### 输出格式

#### Console

终端下（集群视图）：

```text
Velocity · Running · Done
Node:       /srv/proxy
Run ID:     9a1b2c3d
Origin:     direct
Process:    PID 51200 · up 12m 30s
Proxy port: 25577 (velocity.toml) · listening 0.0.0.0:25577
Java TCP:   0.0.0.0:25577
Channel:    stdin
Listeners:  1

Root:
├─── lobby  [Paper]   Running · Done  127.0.0.1:25565 (inherit)  [owned]
└─── game   [Fabric]  Running · Done  127.0.0.1:30000 (auto)     [owned]
```

重定向下显式传入 `--console`：

```text
domain: node
state: running
stage: done
node: /srv/proxy
run_id: 9a1b2c3d
origin: direct
pid: 51200
uptime_ms: 750000
planned_port: 25577 (velocity.toml)
listen: 0.0.0.0:25577
java_listen: 0.0.0.0:25577
channel: stdin
listeners: 1

cluster:
  - lobby [paper] running (done) addr=127.0.0.1:25565 policy=inherit on_stop=owned flag=ok target=/srv/lobby
  - game [fabric] running (done) addr=127.0.0.1:30000 policy=auto on_stop=owned flag=ok target=/srv/game
```

#### TSV

全部可选列名（27 列，视图不适用的列输出空串）：

```text
parent_path  route  target_kind  target  domain  loader  state  stage  run_id  pid  uptime_ms
planned_port  port_source  planned_addr  routed_addr  listen  listening  java_listen
rcon_endpoint  rcon_listen  rcon_status  listeners  port_policy  on_stop  origin  flag  detail
```

**单实例默认 13 列**（未配置 `[cluster]` 或传入 `--no-graph`）：

```text
target	state	stage	run_id	pid	uptime_ms	planned_port	port_source	listen	java_listen	listeners	origin	detail
/srv/proxy	running	done	9a1b2c3d	51200	750000	25577	velocity.toml	0.0.0.0:25577	0.0.0.0:25577	1	direct	
```

| 列名 | 说明 |
| --- | --- |
| `target` | 节点规范路径 |
| `state` | 托管状态（`no_managed_run` / `running` / `stopping` / `killing` / `restarting` / `exited`） |
| `stage` | 运行阶段（`starting` / `done` / `stopping` / `exited`） |
| `run_id` | 托管运行 ID |
| `pid` | Java 进程 PID |
| `uptime_ms` | 运行时长（毫秒） |
| `planned_port` | 计划代理端口号 |
| `port_source` | 端口来源（`argument` / `velocity.toml`） |
| `listen` | 匹配计划端口的监听地址 |
| `java_listen` | Java 进程树全部 TCP 监听地址 |
| `listeners` | 活跃监听器数量 |
| `origin` | 启动来源（`direct` 或 `cluster:...`） |
| `detail` | 退出原因或重启倒计时详情 |

**集群拓扑默认 17 列**（第 1 行为根代理自身，随后按 DFS 顺序输出子服边）：

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok
/srv/proxy	game	managed	/srv/game	server	fabric	running	done	e5f6a7b8	51280	127.0.0.1:30000	127.0.0.1:30000	true	auto	owned	cluster:game@/srv/proxy#9a1b2c3d	ok
```

`flag` 取值：`ok`、`shared`、`cycle`、`drift`、`offline`、`error`。

#### JSON

结构定义：

```ts
type StatusOutput =
  | ({ mode: "single" } & SingleStatus)
  | {
      mode: "cluster";
      root: SingleStatus;
      graph: {
        root_path: string;
        root_loader: string;
        root_routes: Record<string, string>;
        shared_targets: string[];
        children: ClusterNode[];
      };
    };

type SingleStatus = {
  domain: "node" | "server";
  server: string;
  managed: boolean;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  chunk_progress: number | null; // Velocity 节点为 null
  origin: Origin | null;
  channel: { communication: string; actual: string } | null;
  logs: { oldest: number; latest: number } | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  live: {
    listeners: number;
    process: {
      pid: number;
      uptime_ms: number;
      planned_port: { port: number; source: string } | null;
      network_available: boolean;
      listen: string[];
      java_listen: string[];
      rcon: null;
    } | null;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};

type ClusterNode = {
  parent_path: string;
  route: string;
  target_kind: "managed" | "external";
  target: string;
  domain: "node" | "server" | null;
  loader: string | null;
  state: string;
  stage: string | null;
  run_id: string | null;
  pid: number | null;
  uptime_ms: number | null;
  planned_port: number | null;
  planned_addr: string | null;
  routed_addr: string | null;
  listening: boolean | null;
  port_policy: string | null;
  on_stop: "keep" | "owned" | "always" | null;
  spawned_by_parent: boolean;
  origin: Origin | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  flag: "ok" | "shared" | "cycle" | "drift" | "offline" | "error";
  drift_detail: string | null;
  error: string | null;
  children: ClusterNode[];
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

示例（单实例）：

```json
{
  "mode": "single",
  "domain": "node",
  "server": "/srv/proxy",
  "managed": true,
  "run_id": "9a1b2c3d",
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
    "communication": "stdin",
    "actual": "stdin"
  },
  "logs": {
    "oldest": 0,
    "latest": 320
  },
  "restarting": null,
  "exit": null,
  "live": {
    "listeners": 1,
    "process": {
      "pid": 51200,
      "uptime_ms": 750000,
      "planned_port": {
        "port": 25577,
        "source": "velocity.toml"
      },
      "network_available": true,
      "listen": ["0.0.0.0:25577"],
      "java_listen": ["0.0.0.0:25577"],
      "rcon": null
    }
  },
  "remote": null
}
```

示例（集群）：

```json
{
  "mode": "cluster",
  "root": {
    "domain": "node",
    "server": "/srv/proxy",
    "managed": true,
    "run_id": "9a1b2c3d",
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
      "communication": "stdin",
      "actual": "stdin"
    },
    "logs": {
      "oldest": 0,
      "latest": 320
    },
    "restarting": null,
    "exit": null,
    "live": {
      "listeners": 1,
      "process": {
        "pid": 51200,
        "uptime_ms": 750000,
        "planned_port": {
          "port": 25577,
          "source": "velocity.toml"
        },
        "network_available": true,
        "listen": ["0.0.0.0:25577"],
        "java_listen": ["0.0.0.0:25577"],
        "rcon": null
      }
    },
    "remote": null
  },
  "graph": {
    "root_path": "/srv/proxy",
    "root_loader": "velocity",
    "root_routes": {
      "lobby": "127.0.0.1:25565"
    },
    "shared_targets": [],
    "children": [
      {
        "parent_path": "/srv/proxy",
        "route": "lobby",
        "target_kind": "managed",
        "target": "/srv/lobby",
        "domain": "server",
        "loader": "paper",
        "state": "running",
        "stage": "done",
        "run_id": "a1b2c3d4",
        "pid": 51240,
        "uptime_ms": 745000,
        "planned_port": 25565,
        "planned_addr": "127.0.0.1:25565",
        "routed_addr": "127.0.0.1:25565",
        "listening": true,
        "port_policy": "inherit",
        "on_stop": "owned",
        "spawned_by_parent": true,
        "origin": {
          "kind": "cluster",
          "parent": "/srv/proxy",
          "parent_run_id": "9a1b2c3d",
          "route": "lobby"
        },
        "restarting": null,
        "exit": null,
        "flag": "ok",
        "drift_detail": null,
        "error": null,
        "children": []
      }
    ]
  }
}
```

### 备注

- **六类托管状态**：`No managed run`、`Running`（`Starting` / `Done` / `Stopping` / `Exited`）、`Stopping`、`Killing`、`Restarting`、`Exited`，均以退出码 `0` 返回。
- **计划代理端口来源**：优先取启动参数（`proxy.port`、`-p`、`-O` 或 `proxy.extraArguments` 中的 `--port`，来源记为 `argument`）；未指定时读取 `<workingDirectory>/velocity.toml` 中的 `bind` 端口（来源记为 `velocity.toml`）。
- **集群节点标记**：拓扑树中按节点状态标注 `[owned]`、`[keep]`、`[always]`、`[shared]`、`[shared ↑]`、`[drift: ...]`、`[cycle]`、`[offline]` 与 `[error: ...]`。

---

## `mcpm node status -d`

以固定周期持续轮询并动态展示 Velocity 节点与集群的实时状态，支持交互式 TUI、流式 Console、流式 TSV 与 NDJSON。

```text
mcpm node status -d [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-d`, `--dynamic` | 开启持续轮询动态状态模式 |
| `--interval <DURATION>` | 轮询间隔时长（默认 `1s`，最小 `100ms`） |
| `--no-graph` | 仅监控当前节点自身，跳过集群拓扑遍历 |
| `-H`, `--headers` | 在 **TSV** 模式下仅首帧输出列名表头 |
| `--columns <COLS>` / `--column <COL>` | 选择 **TSV** 输出列 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 进入交互式实时监控（默认每 1 秒刷新）
mcpm node status ./proxy -d

# 每 500 毫秒刷新一次
mcpm node status ./proxy -d --interval 500ms

# 以 Console 文本帧持续输出
mcpm node status ./proxy -d --console

# 以 TSV 帧流持续输出并仅首帧打印表头
mcpm node status ./proxy -d --tsv --headers

# 以 NDJSON 流持续输出
mcpm node status ./proxy -d --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 实时更新视图，支持按键切换至 `attach`、刷新与滚动 |
| `console` | `--console`（或非交互终端降级） | 按周期连续输出带时间戳帧头的状态快照 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 按空行分隔连续输出 TSV 快照帧 |
| `json` | `--json` / `--format json` | 每周期输出一行紧凑 NDJSON 状态快照 |

### 输出格式

#### TUI

顶部显示最近刷新时间、刷新周期与操作快捷键，主体与静态 `mcpm node status` 视图一致并持续更新：

```text
Updated 12:05:10 (every 1s)  ·  [a] attach  [r] refresh  [q] quit

Velocity · Running · Done
Node:       /srv/proxy
Run ID:     9a1b2c3d
Origin:     direct
Process:    PID 51200 · up 17m 40s
Proxy port: 25577 (velocity.toml) · listening 0.0.0.0:25577
Java TCP:   0.0.0.0:25577
Channel:    stdin
Listeners:  1

Root:
├─── lobby  [Paper]   Running · Done  127.0.0.1:25565 (inherit)  [owned]
└─── game   [Fabric]  Running · Done  127.0.0.1:30000 (auto)     [owned]
```

| 按键 | 行为 |
| --- | --- |
| `q` / `Esc` / `Ctrl+C` | 退出动态监控（Velocity 保持后台运行） |
| `a` | 切换到交互控制台（优先聚焦 `Root`） |
| `r` | 立即刷新一次状态 |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | 上下滚动集群列表 |

#### Console

每次刷新先输出时间戳帧头，再输出当帧状态内容：

```text
─── 12:05:10 (every 1s) ───
Velocity · Running · Done
Node:       /srv/proxy
...
```

重定向下显式 `--console` 使用 `[HH:MM:SS interval=1s]` 帧头配键值对格式：

```text
[12:05:10 interval=1s]
domain: node
state: running
stage: done
node: /srv/proxy
...
```

#### TSV

帧与帧之间以空行分隔；传入 `-H`/`--headers` 时仅在首帧输出表头行：

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok

		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok
```

#### JSON

每刷新周期向 `stdout` 输出一行紧凑 [`StatusOutput`](#json) 对象（NDJSON）：

```json
{"mode":"single","domain":"node","server":"/srv/proxy","managed":true,"run_id":"9a1b2c3d","state":"running","stage":"done","chunk_progress":null,"origin":{"kind":"direct","parent":null,"parent_run_id":null,"route":null},"channel":{"communication":"stdin","actual":"stdin"},"logs":{"oldest":0,"latest":320},"restarting":null,"exit":null,"live":{"listeners":1,"process":{"pid":51200,"uptime_ms":750000,"planned_port":{"port":25577,"source":"velocity.toml"},"network_available":true,"listen":["0.0.0.0:25577"],"java_listen":["0.0.0.0:25577"],"rcon":null}},"remote":null}
```

### 备注

- **容错继续轮询**：单次查询遇到瞬时错误时输出错误提示并继续下一轮轮询；在 JSON 模式下向 `stderr` 输出单行错误 JSON 并继续运行。
- **管道关闭退出**：下游管道关闭或按下 `Ctrl+C` 时正常结束监控进程。
