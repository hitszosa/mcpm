# 停止、强杀与状态等待

`mcpm stop`、`mcpm kill` 和 `mcpm wait` 提供非交互的服务端生命周期控制与同步等待，适合与 `mcpm launch -D`、[`mcpm logs`](logs.md)、[`mcpm exec`](exec.md) 及 [`mcpm status`](status.md) 组合使用。

> **Velocity 节点自动路由**：当 `[PATH]` 在目标 Host 上解析为 Velocity 节点工作区时，`stop`（发送 `shutdown`）、`kill` 与 `wait` 自动路由至 [Velocity 节点运维](../node/operations.md#mcpm-node-stop)（`wait -u rcon` 报错拒绝）。

目标选择见 [README](README.md)。

## `mcpm stop`

```text
mcpm stop [OPTIONS] [PATH]
```

向运行中的服务端发送 `stop`，或在等待自动重启（`Restarting`）期间取消待执行的重启。

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-w`, `--wait <MODE>` | 等待模式：`self`（仅等待当前目标进程退出，Minecraft 服务端默认）、`none`（派发停止请求后立即返回）或 `all`（等待 Velocity 节点及按 `onStop` 策略被级联关停的所有集群子节点退出，Velocity 节点默认；仅限 Velocity 节点，对 Minecraft 服务端报错拒绝）。 |
| `-W`, `--no-wait` | `--wait none` 的简写：发送停止请求后立即返回，不等待进程退出；与 `-w`、`-t`、`--kill-on-timeout` 互斥。 |
| `-t`, `--timeout <DURATION>` | 等待退出的全局最长时间（如 `30s`、`2m`、`1m30s`、`500ms` 或纯秒数 `30`）；与 `-W` 及 `-w none` 互斥。 |
| `--kill-on-timeout` | 超过 `--timeout` 仍未退出时，对尚未退出的目标升级为强制终止；要求同时指定 `-t`。 |

### 行为

- 默认在 Minecraft 服务端上等待自身退出（`self`），在 Velocity 节点上等待自身及所有级联关停子节点退出（`all`），返回 `0` 后可安全执行备份或 `stash` 切换。
- 等待期间在终端 stderr 实时展示当前正在等待退出的服务器；全部退出后自动清除等待提示，在 stdout 输出简洁汇总结果。
- **幂等**：若目标（以及 `all` 模式下被级联关停的子节点）已经停止或尚无托管运行记录，命令以退出码 `0` 返回。
- 超过 `--timeout` 时，默认以非零状态失败并在 stderr 逐条列出所有尚未退出的服务器，不会擅自强杀；显式传入 `--kill-on-timeout` 时，在 stderr 列出超时目标并升级为强制终止。
- 等待期间按 `Ctrl+C` 仅停止等待（退出码 `130`），后台停机流程继续完成，不升级强杀。

## `mcpm kill`

```text
mcpm kill [OPTIONS] [PATH]
```

立即强制终止托管 Java 进程，或取消等待中的自动重启。

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-W`, `--no-wait` | 发出强杀请求后立即返回，不等待退出回执落盘。 |

若实例已退出或无托管运行记录，幂等返回 `0`。

## `mcpm wait`

```text
mcpm wait [OPTIONS] -u <STATE> [PATH]
```

基于事件订阅只读等待服务端到达目标状态，不在客户端做周期性轮询。

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-u`, `--until <STATE>` | 目标状态：`done`（Minecraft 启动完成）、`rcon`（RCON 已连接）或 `exited`（进程已退出）。 |
| `-t`, `--timeout <DURATION>` | 最长等待时间（如 `60s`、`2m`）。 |

### 行为

- 等待 `done` 或 `rcon` 期间，如果 Java 提前退出或崩溃，命令立即以非零状态失败并汇报退出原因。
- 等待 `rcon` 时，若当前运行未启用 RCON 或配置不可用，命令立即报错退出。
- 等待 `exited` 时，若当前已无托管运行记录，立即返回 `0`。
- 等待期间按 Ctrl+C 退出客户端（退出码 `130`），不影响运行中的服务端。

## 典型自动化流程

```sh
# 后台启动并等待启动完成
mcpm launch ./server -D -w done

# 等待 RCON 就绪后执行命令
mcpm wait ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server is live"

# 优雅停服，超时 60 秒后强杀
mcpm stop ./server -t 60s --kill-on-timeout
```

## 输出模式

- **Console**：stdout 输出简洁状态结果；幂等提示与超时升级警告写入 stderr。
- **Raw**（`--raw` 或 stdout 重定向）：stdout 输出单行 4 列制表符分隔值（TSV）：`action\tstate\trun_id\tdetail`。

| 命令 | `action` | `state` | 说明 |
| --- | --- | --- | --- |
| `stop` | `already_stopped` | `no_managed_run` 或 `exited` | 目标（及 `all` 模式下的级联子节点）已处于停止状态 |
| `stop` | `stop_sent` | `stopping` | 已发送停止请求（`-w none` / `-W`） |
| `stop` | `cancelled_restart` | `exiting` 或 `exited` | 已取消待执行的自动重启 |
| `stop` | `stopped` | `exited` | 目标（及 `all` 模式下的级联子节点）已正常或异常退出 |
| `stop` | `killed` | `exited` | 目标或任一级联子节点在超时后通过 `--kill-on-timeout` 强制终止 |
| `kill` | `already_exited` | `no_managed_run` 或 `exited` | 服务端已退出 |
| `kill` | `kill_sent` | `killing` | 已发送强杀请求（`-W`） |
| `kill` | `killed` | `exited` | 服务端已被强制终止并完成收尾 |
| `wait` | `reached` | `done`、`rcon` 或 `exited` | 已到达目标状态 |
