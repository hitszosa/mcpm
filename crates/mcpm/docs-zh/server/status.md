# 状态查询

`mcpm status` 查询服务端当前的托管运行状态，包括生命周期、进程信息、端口监听、RCON 状态与在线监听器数量。该命令为只读操作，适用于后台运行后的日常检查、故障排查和脚本监控。

> **Velocity 节点自动路由**：当 `[PATH]` 在目标 Host 上解析为 Velocity 节点工作区时，`mcpm status` 自动路由至 [Velocity 节点状态](../node/operations.md#mcpm-node-status)（展示代理端口与 Java 监听，不含 RCON 与崩溃报告字段；配置 `[cluster]` 时默认输出集群实时拓扑图，并支持 `-d`/`--dynamic` 动态实时监控）。`--no-graph` 与 `-d`/`--dynamic` 仅限 Velocity 节点，在 Minecraft 服务端工作区上会报错拒绝。

目标选择见 [README](README.md)。

## 命令形式

```text
mcpm status [OPTIONS] [PATH]
```

## 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 服务端目录、已登记的 Remote workspace 或 `@route[/subroute...]` 集群子节点，默认当前目录 `.`。 |
| `-d`, `--dynamic` | 持续轮询并以半屏内联 TUI（或 Console/Raw 流）动态展示 Velocity 状态（仅限 Velocity 节点；在 Minecraft 服务端上报错拒绝）。 |
| `--interval <DURATION>` | 动态状态轮询周期（默认 `1s`，最小 `100ms`；要求配合 `-d`/`--dynamic`）。 |
| `--no-ui` | 在 `-d`/`--dynamic` 模式下禁用半屏内联 TUI，改为 Console 时间戳快照流。 |
| `--no-graph` | 跳过 `[cluster]` 拓扑遍历，仅输出根 Velocity 节点状态（仅限 Velocity 节点；在 Minecraft 服务端上报错拒绝）。 |
| `-H`, `--headers` | 在 Raw 模式下输出表头（`--dynamic` 模式仅在首帧输出）；Console/TUI 下忽略。 |

通用选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs` 见 [README](../README.md#通用选项)。

## 示例

```sh
mcpm status ./server
mcpm status ./server --raw --headers
mcpm status ./workspace
mcpm --ssh 'ssh user@host' status /srv/minecraft
```

## 状态与退出码

命令按目标主机上的托管运行状态返回以下六类结果，均为有效状态，以退出码 `0` 返回：

| 状态 | 含义 |
| --- | --- |
| `No managed run` | 已登记的服务端目录，当前没有托管运行记录。 |
| `Running` | Java 进程正在运行。 |
| `Stopping` | 服务端正在停止。 |
| `Killing` | 正在强制终止 Java 进程。 |
| `Restarting` | 等待按重启策略重新启动；同时展示剩余时间、规则名、尝试次数和上次退出原因。 |
| `Exited` | 最近一次托管运行已结束；同时展示退出原因。 |

退出原因分为四类：

- `Clean exit (exit code 0)`：正常退出。
- `Crashed (exit code N)`：非零退出。
- `Killed by MCPM (exit code N)`：由 mcpm 强制终止。
- `Killed externally`：被外部信号或外部操作终止。

目录无效或未完成当前版本登记、SSH 连接失败、运行记录损坏，或运行中的托管实例失联时，命令报错并以非零状态退出。

## Console 输出

stdout 为终端且未指定 `--raw` 时使用 Console 输出，`NO_COLOR` 关闭颜色：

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

各字段按当前状态按需显示：

- **首行**：主状态；`Running` 和 `Stopping` 附带 Minecraft 阶段（`Starting or unknown`、`Generating chunks (N%)`、`Done`、`Stopping`、`Exited`）；`Restarting` 附带倒计时与上次退出原因；`Exited` 附带退出原因。
- **Server**：目标主机上的规范服务端路径；通过 Remote workspace 查询时在末尾标注远端目标。
- **Run ID**：托管运行标识；无运行记录时省略。
- **Origin**：该次运行的启动来源（`direct` 或 `cluster · <route> (<parent>)`）；无运行记录时省略，自动重启期间保持不变。
- **Process**：当前 Java 进程的 PID 和运行时长；仅在 Java 进程存活时显示，自动重启后重新计时。
- **Game port**：计划游戏端口与来源，以及该 Java 进程实际监听的匹配 TCP 地址；仅在 Java 进程存活时显示。
- **RCON**：RCON 配置状态、监听地址和连接状态（`connected`、`unknown`、`unavailable`）；仅在 Java 进程存活时显示。
- **Channel**：当前生效的命令通道与配置的通道策略；仅在实例仍处于托管生命周期时显示。
- **Listeners**：当前已就绪的命令结果订阅客户端数量（例如活跃的 `launch` 或 `attach` 界面）；在自动重启等待期间保持计数。

## 端口、RCON 与监听

### 计划游戏端口

计划游戏端口按以下优先级确定：

1. **启动参数（`argument`）**：来自 `conf.toml` 中的 `server.port`、启动时的 `-p` / `-O` 覆盖，或附加参数中明确的 `--port`。
2. **服务端配置（`properties`）**：启动参数未指定端口且参数边界明确时，读取 Java 工作目录下 `server.properties` 中的 `server-port`。若首次启动瞬间 `server.properties` 尚未生成，待服务端写入该文件后，后续 `status` 查询会自动读取 `server-port`。

端口值为 `0`、非法值、未配置，或附加参数包含未识别选项时，计划游戏端口显示为 `unknown`。

### RCON 配置

RCON 配置在每次启动或自动重启 Java 进程时，从 Java 工作目录（`launch.toml` 的 `process.workingDirectory`，默认服务端根目录）下的 `server.properties` 读取一次：

- 未启用或文件缺失时显示 `disabled`。
- 配置语法错误或字段非法时显示 `invalid`。
- 已配置时显示 `<主机>:<端口>`；省略 `rcon.port` 而沿用默认端口 `25575` 时标注 `(default)`。

运行期间修改 `server.properties` 会在下一次启动或自动重启后生效。

### TCP 监听观测

查询状态时，mcpm 按需读取目标主机操作系统中归属当前托管 Java 进程树的 TCP 监听端点，并分别与计划游戏端口和 RCON 配置端点匹配：

- **匹配到监听地址**：显示 `listening <地址列表>`。
- **未匹配到监听地址**：显示 `not listening`。
- **实际监听与计划不一致**：当计划游戏端口为 `unknown`，或计划端口未监听但该 Java 进程监听了其他 TCP 端口时，Console 追加显示 `java listening <地址列表>`。
- **无法观测**：当操作系统权限受限或 RCON 主机名无法解析时，对应监听状态显示为 `listen unknown`。

状态查询仅读取目标主机的套接字信息，不建立 RCON 连接。

## Raw 输出

指定 `--raw` 或 stdout 被重定向时，输出单行 15 列制表符分隔值（TSV）。指定 `--headers` 时在首行输出列名。

值中的反斜杠、制表符和换行符会做转义；IPv6 地址使用方括号格式；多个监听地址按地址排序并用英文逗号分隔；未知或不适用字段留空。

| 列 | 列名 | 取值与说明 |
| --- | --- | --- |
| 1 | `state` | `no_managed_run`、`running`、`stopping`、`killing`、`restarting`、`exited` |
| 2 | `minecraft_state` | `generating_chunks`、`done`、`stopping`、`exited`，或空 |
| 3 | `server` | 目标主机上的规范服务端路径 |
| 4 | `run_id` | 托管运行 ID |
| 5 | `pid` | 当前 Java 进程 PID |
| 6 | `uptime_ms` | 当前 Java 进程运行时长（毫秒） |
| 7 | `planned_game_port` | 计划游戏端口号（`1`–`65535`） |
| 8 | `planned_game_port_source` | `argument` 或 `properties` |
| 9 | `game_listen` | 匹配计划游戏端口的 Java TCP 监听地址列表（逗号分隔） |
| 10 | `rcon_endpoint` | 已配置的 RCON 端点（`<host>:<port>`） |
| 11 | `rcon_listen` | 匹配 RCON 端点的 Java TCP 监听地址列表（逗号分隔） |
| 12 | `rcon_status` | `connected`、`unavailable`，或空 |
| 13 | `listeners` | 活跃命令结果订阅数量 |
| 14 | `detail` | 附加结构化详情，见下表 |
| 15 | `origin` | 启动来源：`direct`、`cluster:<route>@<parent>[#<parent_run_id>]`，或在 `no_managed_run` 时为空 |

`detail` 列格式：

| 场景 | 格式 |
| --- | --- |
| 区块生成中 | `progress=<百分比>%` |
| 等待自动重启 | `previous_exit=<退出原因>;rule=<规则名>;attempt=<次数>;delay_ms=<总延迟>;remaining_ms=<剩余毫秒>` |
| 运行已退出 | `exited`、`crashed;code=<退出码>`、`killed_by_kacco;code=<退出码>` 或 `killed_by_user` |
| 其他情况 | 空 |
