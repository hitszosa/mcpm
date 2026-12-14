# 停机、强杀与等待（`stop`、`kill`、`wait`）

用于对托管 Minecraft 服务端执行优雅停机、强制终止和事件驱动状态等待，适合与 `mcpm launch -D`、[`mcpm status`](status.md)、[`mcpm logs`](logs.md) 及 [`mcpm exec`](exec.md) 组合使用。

对 Velocity 节点工作区执行这些命令会自动路由至 [Velocity 节点停机、强杀与等待](../node/control.md#mcpm-node-stop)。

[English](../../docs/server/control.md)

---

## `mcpm stop`

向运行中的 Minecraft 服务端发送 `stop` 优雅停机，或在 `Restarting` 状态下取消待执行的自动重启。

```text
mcpm stop [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-w`, `--wait <MODE>` | 等待模式：`self`（Minecraft 服务端默认）、`none`（不等待）或 `all`（Velocity 节点默认，含级联子服） |
| `-W`, `--no-wait` | `--wait none` 简写，与 `-w`、`-t`、`--kill-on-timeout` 互斥 |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `30s`、`2m`、`1m30s`、`500ms`），与 `-W` 及 `-w none` 互斥 |
| `--kill-on-timeout` | 超过 `--timeout` 仍未退出时升级为强制终止，需配合 `-t` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 优雅停止服务端并等待退出完成
mcpm stop ./server

# 设置 60 秒超时并在超时后强制终止
mcpm stop ./server -t 60s --kill-on-timeout

# 发送停机指令后立即返回
mcpm stop ./server -W

# 输出 JSON 结果
mcpm stop ./server --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端等待期间在 `stderr` 显示等待进度，完成后在 `stdout` 输出单行结果 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下在 `stdout` 输出单行停机结果：

```text
Stopped · Clean exit (exit code 0) (run 8f3c1e2a)
```

目标已停止或传入 `-W` 时示例：

```text
Server is already stopped (Clean exit (exit code 0))
```

```text
Stop sent (run 8f3c1e2a)
```

重定向（非终端）下输出紧凑键值对摘要：

```text
Stopped server (exit=EXITED(0), run_id=8f3c1e2a)
```

#### JSON

结构定义：

```ts
type StopOutput = {
  action: "stopped" | "stop_sent" | "cancelled_restart" | "already_stopped" | "killed";
  state: "exited" | "no_managed_run" | "exiting" | "stopping";
  domain: "server" | "node";
  run_id: string | null;
  cancelled_restart: boolean;
  root_killed_on_timeout: boolean;
  subnodes_stopped: number;
  killed_subnodes: {
    path: string;
    run_id: string;
    domain: "server" | "node";
    route: string | null;
  }[];
  exit: ExitReason | null;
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
  "action": "stopped",
  "state": "exited",
  "domain": "server",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "cancelled_restart": false,
  "root_killed_on_timeout": false,
  "subnodes_stopped": 0,
  "killed_subnodes": [],
  "exit": {
    "kind": "exited",
    "shell_code": 0,
    "exit_code": 0,
    "signal": null,
    "crash_reports": []
  }
}
```

### 备注

- **幂等性**：目标已停止或无托管运行记录时以退出码 `0` 返回。
- **超时与中断**：超过 `--timeout` 且未传 `--kill-on-timeout` 时命令失败并在 `stderr` 列出尚未退出的目标；传入 `--kill-on-timeout` 时对超时目标升级强杀。等待期间按 `Ctrl+C` 时客户端以退出码 `130` 退出，后台停机流程继续完成。

---

## `mcpm kill`

立即强制终止运行中的托管 Java 进程，或取消等待中的自动重启。

```text
mcpm kill [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-W`, `--no-wait` | 派发强杀后立即返回，不等待最终退出 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 立即强制终止并等待进程退出
mcpm kill ./server

# 派发强杀后立即返回
mcpm kill ./server -W

# 输出 JSON 结果
mcpm kill ./server --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出单行结果 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
Killed · Killed by kacco (exit code 137) (run 8f3c1e2a)
```

重定向（非终端）下：

```text
Killed server (exit=KilledByKacco(SIGKILL), run_id=8f3c1e2a)
```

#### JSON

结构定义（`ExitReason` 见 [`mcpm stop`](#json)）：

```ts
type KillOutput = {
  action: "killed" | "kill_sent" | "already_exited";
  state: "exited" | "no_managed_run" | "killing";
  domain: "server" | "node";
  server: string;
  run_id: string | null;
  exit: ExitReason | null;
};
```

示例：

```json
{
  "action": "killed",
  "state": "exited",
  "domain": "server",
  "server": "/srv/mc/survival",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "exit": {
    "kind": "killed_by_kacco",
    "shell_code": 137,
    "exit_code": null,
    "signal": 9,
    "crash_reports": []
  }
}
```

### 备注

- **幂等性**：进程已退出或无托管运行记录时以退出码 `0` 返回。

---

## `mcpm wait`

事件驱动只读等待 Minecraft 服务端到达指定的目标生命周期状态。

```text
mcpm wait [OPTIONS] -u <done|rcon|exited> [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-u`, `--until <STATE>` | 必填，目标状态：`done`（启动完成）、`rcon`（RCON 已连接）或 `exited`（进程已退出） |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `60s`、`2m`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 等待服务端加载完成（最长 2 分钟）
mcpm wait ./server -u done -t 2m

# 等待 RCON 连接就绪
mcpm wait ./server -u rcon -t 30s

# 等待服务端完全退出并输出 JSON
mcpm wait ./server -u exited --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出单行到达回执 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
Reached done (run 8f3c1e2a)
```

重定向（非终端）下：

```text
Reached done (domain=server, state=running, stage=done, rcon=connected, run_id=8f3c1e2a)
```

#### JSON

结构定义（`ExitReason` 见 [`mcpm stop`](#json)）：

```ts
type WaitOutput = {
  target: "done" | "rcon" | "exited";
  domain: "server" | "node";
  server: string;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  rcon_status: "connected" | "unavailable" | "unknown" | null;
  exit: ExitReason | null;
};
```

示例：

```json
{
  "target": "done",
  "domain": "server",
  "server": "/srv/mc/survival",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "state": "running",
  "stage": "done",
  "rcon_status": "connected",
  "exit": null
}
```

### 备注

- **提前退出与 RCON 不可用**：等待 `done` 或 `rcon` 期间若进程提前退出或崩溃，命令立即返回错误并附带退出原因；等待 `rcon` 且当前运行未启用 RCON 或配置无效时立即返回错误。
- **无活跃运行**：服务端当前无活跃托管运行时，等待 `exited` 立即返回退出码 `0`。
- **客户端中断**：等待期间按 `Ctrl+C` 以退出码 `130` 退出客户端，不影响服务端运行。
