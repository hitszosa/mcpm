# 启动与连接（`launch`、`attach`）

用于启动托管 Minecraft 服务端并进入交互控制台、通过 `-D` 在后台启动服务端，或连接到运行中的服务端查看实时日志与交互执行命令。

对 Velocity 节点工作区执行 `mcpm launch` 与 `mcpm attach` 会自动路由至 [Velocity 节点启动与连接](../node/launch.md#mcpm-node-launch)。

[English](../../docs/server/launch.md)

---

## `mcpm launch`

读取 `launch.toml` 与 `conf.toml` 启动托管 Java 服务端，并直接进入前台交互控制台查看实时日志、运行状态与输入 Minecraft 控制台命令。

```text
mcpm launch [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-j`, `--java <EXECUTABLE>` | 临时覆盖 `java.executable` |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | 临时覆盖最大堆内存（`INITIAL:MAXIMUM` 同时覆盖初始堆） |
| `-G`, `--gc <COLLECTOR>` | 临时覆盖垃圾回收器（`serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon`） |
| `-p`, `--port <PORT>` | 临时覆盖 `server.port`（`1`–`65535`） |
| `--world <DIRECTORY>` | 临时覆盖 `server.world` |
| `-E`, `--extra <ARGUMENT>` | 在 `-O` 之后原样追加一个 JVM 参数 |
| `-O`, `--override <KEY=VALUE>` | 临时覆盖 `conf.toml` 字段（支持 `=`、`+=`、`:=`） |
| `-A`, `--auth <API_URL>` | 临时覆盖 `authlib-injector.apiUrl` |
| `--auth-jar-policy <POLICY>` | 托管认证 JAR 策略：`auto`（默认）、`local` 或 `refresh` |
| `--mirrors <MIRROR,...>` | 下载托管 `authlib-injector` 的镜像尝试顺序 |
| `--mirror-timeout <CONNECT[:READ]>` | 托管 `authlib-injector` 下载连接与读取超时（秒） |
| `-c`, `--communication <MODE>` | 命令通道策略：`auto`（默认，优先 RCON）、`rcon` 或 `stdin` |
| `--no-cluster` | 跳过 `[cluster]` 子服编排（仅适用于 Velocity 节点） |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 启动服务端并进入交互控制台
mcpm launch ./server

# 临时覆盖 Java、堆内存、GC 与监听端口
mcpm launch ./server -j /opt/jdk/bin/java -m 1G:4G -G g1 -p 25566

# 临时追加 JVM 参数或使用 -O 覆盖配置字段
mcpm launch ./server -E '-Dfile.encoding=UTF-8' -Ojvm.threadStack=2M

# 指定使用 RCON 通道启动
mcpm launch ./server --communication rcon

# 启用 JSON 事件流输出
mcpm launch ./server --json

# 启动远端服务端
mcpm --ssh 'ssh user@host' launch /srv/minecraft
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 交互控制台，展示实时日志、状态栏与带补全提示的命令输入区 |
| `console` | 重定向默认、`--console` | 流式文本日志输出，通过标准输入逐行发送命令 |
| `json` | `--json` / `--format json` | 逐行刷新的 NDJSON 事件流 |

### 输出格式

#### TUI

交互终端下进入分区域交互控制台，自上而下展示：

1. **实时日志区**：持续滚动显示服务端 `stdout` / `stderr` 输出、RCON 命令回执与 `@` 内置指令结果。
2. **底部状态栏**：展示 Java 生命周期、服务端运行阶段、命令通道与通信状态（开启 `@speed` 时在其下方显示实时吞吐速率）。
3. **命令输入区**：支持 Minecraft 命令与 `/gamerule` 补全提示（最多展示 5 条候选，`Tab` 补全，`Enter` 发送，输入框为空时按 `↑`/`↓` 浏览历史命令）。

内置指令与快捷键见 [`mcpm attach` · 内置指令与快捷键](#内置指令与快捷键)。

#### Console

流式输出服务端日志行（Java `stderr` 行附带 `[java stderr] ` 前缀）；可通过标准输入逐行发送服务端命令或 `@` 内置指令：

```text
[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4
[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type "help"
```

#### JSON

每行输出一个紧凑 JSON 事件（NDJSON），结构定义如下（`StatusOutput`、`ExitReason`、`Restarting` 见 [状态查询](status.md#json) 与 [停机、强杀与等待](control.md#json)）：

```ts
type AttachEvent =
  | { event: "launch_progress"; message: string; bytes_received: number | null; bytes_total: number | null }
  | { event: "launch_warning"; kind: "jvm_override" | "cluster_auth_overridden"; message: string }
  | { event: "cluster_issue"; parent: string; route: string; target: string | null; message: string }
  | { event: "launch_starting" }
  | { event: "launched"; run_id: string; domain: "server" | "node"; server: string; route: string | null; initial_cursor: number; state: RuntimeState }
  | { event: "focus"; run_id: string; domain: "server" | "node"; server: string; route: string | null; channel: string | null; actual_channel: string; state: RuntimeState }
  | { event: "history_meta"; run_id: string; history_cursor: number; incremental: boolean; omitted_lines: number; gap: { from: number; to: number } | null }
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "log_gap"; from: number; to: number }
  | { event: "state"; run_id: string; channel: string | null; actual_channel: string; state: RuntimeState }
  | { event: "restarting"; run_id: string; previous_exit: ExitReason; rule: string; attempt: number; delay_ms: number; remaining_ms: number }
  | { event: "restart_started"; run_id: string; rule: string; attempt: number; delay_ms: number }
  | { event: "command"; listener_id: string; from_other_listener: boolean; command_id: string; command: string; status: string; channel: string; outcome: string; output: string | null; diagnostic: string | null }
  | { event: "command_gap"; missed: number }
  | { event: "status"; label: string | null; status: StatusOutput }
  | { event: "notice"; source: string; message: string }
  | { event: "error"; source: string; error: ErrorDetail }
  | { event: "exit"; run_id: string; domain: "server" | "node"; route: string | null; exit: ExitReason }
  | { event: "detached"; run_id: string; domain: "server" | "node"; route: string | null };

type RuntimeState = {
  state: "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  chunk_progress: number | null;
  rcon_status: string | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
};
```

示例：

```json
{"event":"launch_starting"}
```

```json
{"event":"launched","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"initial_cursor":0,"state":{"state":"running","stage":"starting_or_unknown","chunk_progress":null,"rcon_status":"unknown","restarting":null,"exit":null}}
```

```json
{"event":"focus","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"channel":"auto","actual_channel":"rcon","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":"connected","restarting":null,"exit":null}}
```

```json
{"event":"log","seq":0,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

```json
{"event":"detached","run_id":"8f3c1e2a","domain":"server","route":null}
```

### 备注

- **配置文件**：需要同时存在 `launch.toml`、`conf.toml` 与 `.mcpm/server.json`。基础示例：

```toml
# launch.toml
[entry]
type = "jar"
path = "server.jar"
```

```toml
# conf.toml
[java]
executable = "java"

[jvm.heap]
initial = "1G"
maximum = "4G"

[server]
nogui = true
```

- **临时覆盖与参数顺序**：快捷选项与 `-O` 仅作用于本次启动，不写回 `conf.toml`。`-Okey=value` 设置标量或追加列表项，`-Okey+=value` 追加列表项，`-Okey:=value` 替换列表（省略值表示清空）。同一标量字段在单次启动中设置一次。JVM 参数依次按 `launch.toml` 的 `jvm.extraArguments`、`conf.toml` 的结构化 `[jvm]` 字段、`conf.toml` 的 `jvm.extraArguments`（含 `-E`）及 `[authlib-injector]` 拼接；若附加参数与结构化字段存在重复选项，启动时在 `stderr` 输出提示告警并继续启动。
- **authlib-injector 认证**：在 `conf.toml` 配置 `[authlib-injector] apiUrl` 或传入 `-A <API_URL>` 启用。未设置 `jar` 时由 mcpm 托管并按 `--auth-jar-policy` 管理（`auto` 复用有效本地文件否则下载，`local` 仅使用本地文件，`refresh` 重新下载最新发布）；显式设置 `jar` 时按服务端相对路径直接引用该文件。
- **命令通道与 RCON**：`auto`（默认）与 `rcon` 优先使用 `server.properties` 中的 RCON（连接或认证不可用时改用 stdin）；`stdin` 仅使用 Java 标准输入。RCON 同步返回完整响应，stdin 投递后从日志查看回显。
- **单实例限制**：同一服务端目录同一时间运行一个托管实例；已有运行中实例时请使用 `attach` 连接或先 `stop`。

---

## `mcpm launch -D`

在后台启动托管 Minecraft 服务端，输出启动回执（可选等待就绪）后立即返回命令行，适用于脚本与自动化编排。

```text
mcpm launch -D [OPTIONS] [PATH]
```

### 选项

支持 [`mcpm launch`](#选项) 的全部启动覆盖、认证、镜像与通道选项，并配合以下后台控制选项：

| 选项 | 说明 |
| --- | --- |
| `-D`, `--detach` | 后台启动并直接返回 |
| `-w`, `--wait [STATE]` | 等待服务端到达 `done`（默认）或 `rcon` 后再返回 |
| `--wait-timeout <DURATION>` | `--wait` 最长等待时长（如 `30s`、`2m`），需配合 `--wait` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 后台启动并立即返回
mcpm launch ./server -D

# 后台启动并等待 Minecraft 完成加载（最长 2 分钟）
mcpm launch ./server -D -w done --wait-timeout 2m

# 后台启动并等待 RCON 就绪，输出 JSON
mcpm launch ./server -D -w rcon --json

# 远端后台启动
mcpm --ssh 'ssh user@host' launch /srv/minecraft -D -w done
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出单行回执，`stderr` 输出准备进度与告警 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

`stdout` 输出单行启动摘要：

```text
Launched server · Running · Starting (run 8f3c1e2a)
```

配合 `-w done` 等待就绪后输出：

```text
Launched server · Running · Done · waited for done (run 8f3c1e2a)
```

#### JSON

结构定义（`RuntimeState` 见 [`mcpm launch`](#json)）：

```ts
type LaunchDetachedOutput = {
  run_id: string;
  domain: "server" | "node";
  server: string;
  route: string | null;
  initial_cursor: number;
  cursor: number;
  waited: "done" | "rcon" | null;
  channel: "auto" | "rcon" | "stdin" | null;
  actual_channel: "rcon" | "stdin" | null;
  state: RuntimeState;
  warnings: {
    kind: "jvm_override" | "cluster_auth_overridden";
    message: string;
  }[];
  cluster_issues: {
    parent: string;
    route: string;
    target: string | null;
    message: string;
  }[];
};
```

示例：

```json
{
  "run_id": "8f3c1e2a",
  "domain": "server",
  "server": "/srv/mc/survival",
  "route": null,
  "initial_cursor": 0,
  "cursor": 14820,
  "waited": "done",
  "channel": "auto",
  "actual_channel": "rcon",
  "state": {
    "state": "running",
    "stage": "done",
    "chunk_progress": null,
    "rcon_status": "connected",
    "restarting": null,
    "exit": null
  },
  "warnings": [],
  "cluster_issues": []
}
```

### 备注

- **等待中途进程退出**：传入 `-w done` 或 `-w rcon` 时，若进程在到达目标状态前退出或崩溃，命令立即返回错误并附带退出原因。
- **后续操作**：后台启动后可通过 `mcpm attach`、`mcpm status`、`mcpm logs`、`mcpm exec` 与 `mcpm stop` 管理实例。

---

## `mcpm attach`

连接到运行中的 Minecraft 服务端，回放最近历史日志并持续接收实时输出、查看状态与交互发送命令。

```text
mcpm attach [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-n`, `--history-lines <LINES>` | 回放历史日志行数上限，默认终端高度（不可用时 `24`），`0` 为仅接收实时输出 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 连接到运行中的服务端
mcpm attach ./server

# 回放最近 100 行历史日志并设置输入区高度
mcpm attach ./server --history-lines 100 --input-height 5

# 以 NDJSON 事件流连接
mcpm attach ./server --json

# 连接远端运行中的服务端
mcpm --ssh 'ssh user@host' attach /srv/minecraft
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 交互控制台，包含实时日志、状态栏与带补全提示的命令输入区 |
| `console` | 重定向默认、`--console` | 流式文本日志输出与标准输入命令交互 |
| `json` | `--json` / `--format json` | 逐行刷新的 NDJSON 事件流 |

### 输出格式

#### TUI

与 [`mcpm launch` · TUI](#tui) 一致，进入交互控制台并回放最近一屏历史日志（历史与实时边界以 `History` 分隔）。

##### 内置指令与快捷键

| 输入 / 快捷键 | 行为 |
| --- | --- |
| `@detach`、`Ctrl+D`、stdin EOF | 断开当前客户端，服务端继续后台运行 |
| `@status` | 展示当前服务端实时状态摘要 |
| `@stop` | 向服务端发送优雅停机指令（或取消自动重启） |
| `@kill` | 立即强制终止 Java 进程（或取消自动重启） |
| `@speed` | 在 TUI 中切换吞吐速率展示（简洁/完整）；Console 下输出一次快照 |
| `@@<命令>` | 原样发送以 `@` 开头的控制台命令（如 `@@stop`） |
| `Ctrl+C` | 首次按下发送优雅停机；停机中再次按下立即强杀 |

通过 RCON 连接后自动加载服务端 `help` 补全候选；加载失败时提示 `Failed to fetch help`。

#### Console

与 [`mcpm launch` · Console](#console) 一致，流式输出清洗后的日志行并接受标准输入命令；`@status`、命令回执与退出报告在重定向下输出至 `stderr`。

#### JSON

与 [`mcpm launch` · JSON](#json) 使用同一套 `AttachEvent` NDJSON 结构（不含 `launch_*` 准备事件），连接后依次推送 `focus`、`history_meta` 与实时 `log` / `state` / `command` / `status` / `exit` / `detached` 事件：

```json
{"event":"focus","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"channel":"auto","actual_channel":"rcon","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":"connected","restarting":null,"exit":null}}
```

```json
{"event":"history_meta","run_id":"8f3c1e2a","history_cursor":14820,"incremental":false,"omitted_lines":0,"gap":null}
```

```json
{"event":"log","seq":14700,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

### 备注

- **多客户端并发**：支持多个客户端同时 `attach` 到同一服务端，命令按顺序执行，其他客户端触发的回执标注 `Executed by another Listener`。新连接仅接收连接之后的命令回执。
- **断开等待**：执行 `@detach` 或断开连接时，客户端会等待当前已提交命令的回执输出完毕再退出。
- **已退出实例**：若实例已退出，`attach` 返回错误，可使用 [`mcpm logs`](logs.md) 查看留存日志或使用 `mcpm launch` 重新启动。
