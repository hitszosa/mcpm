# 日常运维（`launch`、`attach`、`status`、`logs`、`exec`、`stop`、`kill`、`wait`）

用于启动、交互连接、状态观测与脚本化控制托管 Velocity 代理节点的运维命令。

本页所有命令均支持两种等价调用方式：

- **显式节点命令（`mcpm node <命令>`）**：严格要求目标为 Velocity 节点工作区，仅暴露适用于节点的选项。
- **顶层自动路由（`mcpm <命令>`）**：自动识别目标 Host 目录是 Minecraft 服务端还是 Velocity 节点；若对 Velocity 节点传入 Minecraft 专属选项（如 `--auth-jar-policy`、`-A`/`--auth`、`--world`、`-c`/`--communication`、`-w rcon`、`--mirrors`、`--mirror-timeout`、`-r`/`--require-rcon` 或 `-u rcon`），会明确报错拒绝。

全部运维命令统一使用 `-s` / `--server <PATH>`（默认 `.`）指定目标工作区，并继承全局选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs`（见[总览](../README.md#通用选项)）。

[English](../../docs/node/operations.md)

---

## `mcpm node launch`

读取 [`node.toml`](config.md)，校验 Java 与启动参数，以后台独立进程启动 Velocity，并默认进入交互控制台。

```text
mcpm node launch [OPTIONS]
```

若该工作区已有运行中的实例，`launch` 会报错；请先 `attach` 或停止旧实例。

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-j`, `--java <EXECUTABLE>` | 本次启动临时覆盖 `java.executable`。 |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | 临时覆盖 `jvm.maximumHeap`（传入 `INITIAL:MAXIMUM` 时同时覆盖 `jvm.initialHeap`）。 |
| `-G`, `--gc <COLLECTOR>` | 临时覆盖 `jvm.collector`（`serial`、`parallel`、`g1`、`zgc`、`shenandoah`、`epsilon`）。 |
| `-p`, `--port <PORT>` | 临时覆盖 `proxy.port`（`1`–`65535`）；向 Velocity 传入 `--port <PORT>`，不修改 `velocity.toml`。 |
| `-E`, `--extra <ARGUMENT>` | 在 `-O` 列表操作之后原样追加一个 JVM 参数。 |
| `-O`, `--override <KEY=VALUE>` | 临时覆盖 `node.toml` 中任意字段（`=` 设置标量或向列表追加；`+=`/`+` 追加；`:=` 替换或清空列表）。 |
| `-D`, `--detach` | 后台启动，打印运行 ID 后立即返回。 |
| `-w`, `--wait [done]` | 配合 `-D`，等待 Velocity 输出 `Done (<time>s)!` 后再打印运行 ID 并返回。 |
| `--wait-timeout <DURATION>` | `--wait` 的最长等待时长（如 `30s`、`2m`、`500ms`）；要求配合 `--wait`。 |
| `--no-ui` | 使用 Console/Raw 输出，不启用 Inline TUI。 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`）。 |

### 示例

```sh
mcpm node launch -s ./proxy
mcpm launch -s ./proxy -m 512M:1G -p 25577
mcpm node launch -s ./proxy -D -w done
mcpm --ssh 'ssh user@host' node launch -s /srv/velocity -D -w done
```

### 行为说明

- **临时覆盖不落盘**：`-j`、`-m`、`-G`、`-p`、`-E` 与 `-O` 仅作用于本次启动，不改写 `node.toml` 或 `velocity.toml`。
- **命令通道**：Velocity 代理始终通过 Java `stdin` 发送命令（不启用 RCON）。
- **启动进度**：准备阶段（读取 `node.toml`、检查 Java、拉起进程）的进度输出到 stderr，不污染 stdout；准备阶段按 `Ctrl+C` 会在启动 Java 前取消。

---

## `mcpm node attach`

连接到正在运行的 Velocity 节点，查看实时日志与状态并交互发送控制台命令。

```text
mcpm node attach [OPTIONS]
```

节点已退出时 `attach` 报错；请使用 `launch` 启动新实例。

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-n`, `--history-lines <LINES>` | 连接时回放的历史日志行数；默认终端高度（不可用时 `24`），传 `0` 禁用回放。 |
| `--no-ui` | 使用 Console/Raw 输出，不启用 Inline TUI。 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`）。 |

### 内置指令与信号

| 输入 | 行为 |
| --- | --- |
| `@detach`、`Ctrl+D`、stdin EOF | 断开当前客户端连接，Velocity 继续在后台运行。 |
| `@stop` | 发送 `shutdown` 优雅停止 Velocity（或取消待执行的自动重启）。 |
| `@kill` | 立即强制终止 Java 进程（或取消待执行的自动重启）。 |
| `@speed` | 在 TUI 中切换精简/完整速率展示；在 Console/Raw 下输出单次快照。 |
| `@debug <var> <true\|false>` | 切换界面显示调试变量。 |
| `@@<命令>` | 将内置指令名按原样文本发送到 Velocity stdin。 |
| `Ctrl+C` | 首次按下发送 `shutdown`（或取消待执行的自动重启）；停机期间再次按下立即强杀 Java。 |

支持多客户端同时连接；命令按序执行，其他客户端触发的回执会标注 `Executed by another Listener`。

### 命令提示（Inline TUI）

在 Inline TUI 模式下，输入非空文本时会展示命令补全与语法提示：

- **内置 `@` 指令**：`@detach`、`@stop`、`@kill`、`@speed`、`@debug`。
- **Velocity 固定控制台命令**（不带前导 `/`）：`velocity`（`plugins`、`info`、`reload`、`dump`、`heap`）、`shutdown [reason]`、`glist [all]`、`send <player|all> <server>`。玩家专属的 `server` 与内部 `velocity:callback` 不列入控制台提示；插件新增的命令仍可直接输入并发送。输入前导 `/` 时会提示 Velocity 不支持 `/`，按 `Tab` 自动补全时会自动消除该 `/`。

---

## `mcpm node status`

只读查询 Velocity 节点当前的生命周期状态、进程信息、代理端口监听核验、Java TCP 监听地址与在线监听器数量。

```text
mcpm node status [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-H`, `--headers` | 在 Raw 模式下输出表头；Console 模式下忽略。 |

### 示例

```sh
mcpm node status -s ./proxy
mcpm status -s ./proxy --raw --headers
mcpm --ssh 'ssh user@host' node status -s /srv/velocity
```

### 托管状态与 Velocity 生命周期阶段

以下六类合法托管状态均以退出码 `0` 返回：

| 状态 | 含义 |
| --- | --- |
| `No managed run` | 已登记的 Velocity 节点，当前没有托管运行记录。 |
| `Running` | Java 进程正在运行（阶段：`Starting`、`Done`、`Stopping` 或 `Exited`）。 |
| `Stopping` | 正在执行优雅停机（`shutdown` / `end` 或 `stop`）。 |
| `Killing` | 正在强制终止 Java 进程。 |
| `Restarting` | 正按 `[[restart_on]]` 规则等待重启，同时展示倒计时、规则名、尝试次数与上次退出原因。 |
| `Exited` | 最近一次托管运行已结束，同时展示分类后的退出原因。 |

日志识别的 Velocity 生命周期里程碑：

- **`Done`**：匹配 Velocity 输出的 `Done (<time>s)!`（支持整数或小数秒，如 `Done (1s)!`、`Done (0.52s)!`）。
- **`Stopping`**：匹配 Velocity 输出的 `Shutting down the proxy...`。

### 计划代理端口与 TCP 监听观测

Java 存活期间，计划代理端口按以下优先级确定：

1. **启动参数（`argument`）**：合并扫描 `node.toml` 的 `proxy.port`（或 `-p` / `-O` 启动覆盖）与 `proxy.extraArguments`。若出现重复 `-p` / `--port`、非法端口值或未识别的附加代理选项，则按 fail-closed 记为 `unknown`（`port_source` 为空），与 Velocity 的 `joptsimple` 命令行解析行为一致。
2. **原生配置（`velocity.toml`）**：启动参数未指定端口时，读取 `<workingDirectory>/velocity.toml` 中的 `bind` 端口。新建节点首次启动时（启动瞬间 `velocity.toml` 尚未生成且未通过参数指定端口），一旦 Velocity 生成 `velocity.toml`，后续 `mcpm status` / `mcpm node status` 会自动读取其 `bind` 端口（来源标记为 `velocity.toml`）并核验 TCP 监听；若命令行附加参数存在重复 `-p`/`--port` 或未识别选项，仍按 fail-closed 保持 `unknown`。

查询时会读取目标主机上归属当前 Java 进程树的全部 TCP 监听套接字，核验匹配计划端口的监听地址（`proxy_listen`），同时展示 Java 进程树的全部 TCP 监听地址（`java_listen`）。

### Raw 输出

指定 `--raw` 或 stdout 重定向时，输出单行 12 列 TSV（`-H`/`--headers` 附加表头行）：

| 列 | 列名 | 取值与说明 |
| --- | --- | --- |
| 1 | `state` | `no_managed_run`、`running`、`stopping`、`killing`、`restarting` 或 `exited` |
| 2 | `proxy_status` | `starting`、`done`、`stopping`、`exited`，或空 |
| 3 | `run_id` | 托管运行 ID |
| 4 | `pid` | 当前 Java 进程 PID |
| 5 | `uptime_ms` | 当前 Java 进程运行时长（毫秒） |
| 6 | `planned_port` | 计划代理端口号（`1`–`65535`） |
| 7 | `port_source` | `argument`、`velocity.toml`，或空 |
| 8 | `proxy_listen` | 匹配 `planned_port` 的 Java TCP 监听地址列表（逗号分隔） |
| 9 | `java_listen` | 当前 Java 进程树全部 TCP 监听地址列表（逗号分隔） |
| 10 | `listeners` | 活跃命令结果订阅数量 |
| 11 | `exit_kind` | `exit`、`crash`、`killed_by_kacco`、`killed_by_user`，或空 |
| 12 | `exit_detail` | `EXITED(0)`、`CRASHED(<code>)`、`KilledByKacco(<signal>)` / `KilledByKacco`、`KilledByUser`，或在 `restarting` 时为 `previous_exit=<...>;rule=<rule>;attempt=<attempt>;delay_ms=<delay_ms>;remaining_ms=<remaining_ms>` |

---

## `mcpm node logs`

只读查看或实时跟随 Velocity 控制台输出，支持读取最近一次已退出运行的留存日志。

```text
mcpm node logs [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-n`, `--lines <LINES>` | 输出尾部逻辑行数（未指定 `--all` 与 `--since-cursor` 时默认 `100`）。 |
| `-a`, `--all` | 输出全部当前留存日志（stdout 与 stderr 各最多保留 1 MiB）。 |
| `-f`, `--follow` | 持续跟随实时日志，直至 Java 退出或按下 `Ctrl+C`（客户端以 `130` 退出，不影响节点运行）。 |
| `--source <SOURCE>` | 过滤流来源：`all`（默认）、`stdout` 或 `stderr`。 |
| `--since-cursor <SEQ>` | 仅输出单调字节游标 `SEQ` 及之后的新增日志。 |
| `--print-cursor` | 结束时将最终游标与运行 ID 输出到 stderr。 |

`-n`、`-a` 与 `--since-cursor` 三者互斥。Console 模式对识别到的 Velocity 日志头着色，并在 stderr 行前加 `[java stderr] ` 前缀；Raw 模式原样输出字节流，传入 `--print-cursor` 时在 stderr 输出 `cursor=<SEQ>\trun_id=<ID>`。

---

## `mcpm node exec`

通过 Java `stdin` 非交互发送 Velocity 控制台命令。

```text
mcpm node exec [OPTIONS] [--] <COMMAND...>
mcpm node exec [OPTIONS] -i
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-i`, `--stdin` | 从 stdin 逐行读取非空命令串行执行，遇首个错误即停止；与位置参数和 `--command-id` 互斥。 |
| `-f`, `--force` | 即使节点尚未到达 `Done` 也允许发送；已退出节点仍被拒绝。 |
| `--command-id <ID>` | 单条命令的显式幂等键（1–128 字节）。 |

### 示例

```sh
mcpm node exec -s ./proxy "velocity info"
mcpm exec -s ./proxy "velocity plugins"
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i
```

### 行为说明

- **就绪门禁**：默认要求节点处于 `Running · Done`，传入 `-f` 可跳过。
- **原样命令**：不解释 `attach` 的内置指令（如 `@stop`、`@kill`）。命令必须为单行且不超过 16 KiB，不含换行与 NUL 字节。
- **投递与输出**：命令经 Java `stdin` 投递，执行回显出现在节点 stdout 日志中（可用 `logs` 或 `attach` 查看）。投递成功后 `exec` 在 stderr 输出提示、保持 stdout 为空并以 `0` 退出。

---

## `mcpm node stop`

向运行中的 Velocity 发送 `shutdown` 优雅停机，或取消待执行的自动重启。

```text
mcpm node stop [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-W`, `--no-wait` | 派发 `shutdown` 后立即返回，不等待进程退出。 |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `30s`、`2m`、`1m30s`、`500ms` 或纯秒数 `30`）。 |
| `--kill-on-timeout` | 超过 `--timeout` 后升级为强杀，要求配合 `-t`。 |

- 默认等待 Java 进入 `Exited` 状态后返回。
- 幂等：节点已停止或无托管运行记录时以 `0` 退出。
- 等待期间按 `Ctrl+C` 会以 `130` 退出客户端，不会触发强杀。

---

## `mcpm node kill`

立即强制终止托管 Java 进程或取消待执行的自动重启。

```text
mcpm node kill [OPTIONS]
```

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-W`, `--no-wait` | 派发强杀后立即返回，不等待最终退出收据。 |

进程已退出或无托管运行记录时幂等返回 `0`。

---

## `mcpm node wait`

事件驱动只读等待 Velocity 节点到达目标生命周期状态。

```text
mcpm node wait [OPTIONS] -u <done|exited>
```

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的 Velocity 节点目录或 Remote workspace，默认 `.`。 |
| `-u`, `--until <STATE>` | 目标状态：`done`（Velocity 输出 `Done (<time>s)!`）或 `exited`。 |
| `-t`, `--timeout <DURATION>` | 最大等待时长（如 `60s`、`2m`）。 |

- 等待 `done` 期间若进程提前退出或崩溃，立即携带退出原因报错返回。
- 无活跃托管运行时等待 `exited` 立即成功。
- 按 `Ctrl+C` 以退出码 `130` 结束客户端，不影响 Velocity 运行。

### `stop`、`kill`、`wait` 的共用 Raw 输出

Raw 模式（`--raw` 或重定向 stdout）下，`stop`、`kill`、`wait` 与顶层控制命令共享同一 4 列 TSV 格式：

```text
action	state	run_id	detail
```

完整的 `action` / `state` 取值表见[停止、强杀与等待](../server/control.md#输出模式)。
