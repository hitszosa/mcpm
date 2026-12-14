# 停机、强杀与等待（`stop`、`kill`、`wait`）

用于对运行中的 Velocity 节点（及 `[cluster]` 受管子服）执行优雅停机、强制终止和事件驱动状态等待。

本页命令同样支持通过顶层 `mcpm stop`、`mcpm kill` 与 `mcpm wait` 自动路由调用。

[English](../../docs/node/control.md)

---

## `mcpm node stop`

向运行中的 Velocity 发送 `shutdown` 优雅停机（并按 `node.toml` 的 `onStop` 策略回收受管集群子服），或取消待执行的自动重启。

```text
mcpm node stop [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-w`, `--wait <MODE>` | 等待模式：`all`（默认，含级联子服）、`self`（仅当前节点）或 `none`（不等待） |
| `-W`, `--no-wait` | `--wait none` 简写，与 `-w`、`-t`、`--kill-on-timeout` 互斥 |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `30s`、`2m`），与 `-W` 及 `-w none` 互斥 |
| `--kill-on-timeout` | 超时后对未退出目标升级为强制终止，需配合 `-t` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 优雅停止 Velocity 并等待所有级联关停的子服退出
mcpm node stop ./proxy

# 仅等待根代理退出
mcpm stop ./proxy -w self

# 设置 60 秒超时并在超时后强制终止
mcpm node stop ./proxy -t 60s --kill-on-timeout

# 发送停机指令后立即返回
mcpm node stop ./proxy -W

# 输出 JSON 结果
mcpm node stop ./proxy --json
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
Stopped · exited (0) · 2 subnodes stopped (run 9a1b2c3d)
```

目标已停止或传入 `-W` 时示例：

```text
Velocity node is already stopped (exited (0))
```

```text
Stop sent (run 9a1b2c3d)
```

重定向（非终端）下输出紧凑键值对摘要：

```text
Stopped node (exit=exited, subnodes_stopped=2, run_id=9a1b2c3d)
```

#### JSON

结构定义：

```ts
type StopOutput = {
  action: "stopped" | "stop_sent" | "cancelled_restart" | "already_stopped" | "killed";
  state: "exited" | "no_managed_run" | "exiting" | "stopping";
  domain: "node" | "server";
  run_id: string | null;
  cancelled_restart: boolean;
  root_killed_on_timeout: boolean;
  subnodes_stopped: number;
  killed_subnodes: {
    path: string;
    run_id: string;
    domain: "node" | "server";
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
  "domain": "node",
  "run_id": "9a1b2c3d",
  "cancelled_restart": false,
  "root_killed_on_timeout": false,
  "subnodes_stopped": 2,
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

- **幂等与续接**：目标已停止或无托管运行记录时以退出码 `0` 返回；若根节点刚退出而级联子服仍在停机，再次执行 `stop -w all` 会续接等待剩余子服退出。
- **集群 `onStop` 策略**：优雅停机或取消自动重启时，按 `node.toml` 记录的策略处理直接受管子服（`keep` 保持运行、`owned` 仅关闭当前父实例拉起的子服、`always` 关闭全部运行中受管子服）。
- **中途中断等待**：等待期间按 `Ctrl+C` 时客户端以退出码 `130` 退出，已派发的停机流程继续在后台完成。
- **超时处理**：超过 `--timeout` 且未传 `--kill-on-timeout` 时命令失败并在 `stderr` 列出尚未退出的目标；传入 `--kill-on-timeout` 时对超时目标升级强杀。

---

## `mcpm node kill`

立即强制终止运行中的托管 Java 进程，或取消待执行的自动重启。

```text
mcpm node kill [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-W`, `--no-wait` | 派发强杀后立即返回，不等待最终退出 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 立即强杀并等待进程退出
mcpm node kill ./proxy

# 派发强杀后立即返回
mcpm kill ./proxy -W

# 输出 JSON 结果
mcpm node kill ./proxy --json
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
Killed · killed by kacco (run 9a1b2c3d)
```

重定向（非终端）下：

```text
Killed node (exit=killed_by_kacco;code=137, run_id=9a1b2c3d)
```

#### JSON

结构定义（`ExitReason` 见 [`mcpm node stop`](#json)）：

```ts
type KillOutput = {
  action: "killed" | "kill_sent" | "already_exited";
  state: "exited" | "no_managed_run" | "killing";
  domain: "node" | "server";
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
  "domain": "node",
  "server": "/srv/proxy",
  "run_id": "9a1b2c3d",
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
- **集群作用域**：强制终止 Velocity 节点仅作用于该节点自身，保持其 `[cluster]` 子服继续运行。

---

## `mcpm node wait`

事件驱动只读等待 Velocity 节点到达指定的目标生命周期状态。

```text
mcpm node wait [OPTIONS] -u <done|exited> [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-u`, `--until <STATE>` | 必填，目标状态：`done` 或 `exited` |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `60s`、`2m`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 等待代理启动就绪（最长 60 秒）
mcpm node wait ./proxy -u done -t 60s

# 等待代理完全退出
mcpm wait ./proxy -u exited

# 输出 JSON 结果
mcpm node wait ./proxy -u done --json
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
Reached done (run 9a1b2c3d)
```

重定向（非终端）下：

```text
Reached done (domain=node, state=running, stage=done, run_id=9a1b2c3d)
```

#### JSON

结构定义（`ExitReason` 见 [`mcpm node stop`](#json)）：

```ts
type WaitOutput = {
  target: "done" | "exited";
  domain: "node" | "server";
  server: string;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  rcon_status: null;
  exit: ExitReason | null;
};
```

示例：

```json
{
  "target": "done",
  "domain": "node",
  "server": "/srv/proxy",
  "run_id": "9a1b2c3d",
  "state": "running",
  "stage": "done",
  "rcon_status": null,
  "exit": null
}
```

### 备注

- **提前退出**：等待 `done` 期间若进程提前退出或崩溃，命令立即返回错误并附带退出原因。
- **无活跃运行**：节点当前没有活跃托管运行时，等待 `exited` 立即成功返回。
- **客户端中断**：等待期间按 `Ctrl+C` 以退出码 `130` 退出客户端，不影响节点运行。
