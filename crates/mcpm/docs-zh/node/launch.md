# 启动与连接（`launch`、`attach`）

用于启动托管 Velocity 节点（及 `[cluster]` 集群子服）并进入交互控制台，或连接到已在后台运行的 Velocity 节点与集群。

本页命令同样支持通过顶层 `mcpm launch` 与 `mcpm attach` 自动路由调用。

[English](../../docs/node/launch.md)

---

## `mcpm node launch`

读取 [`node.toml`](config.md) 启动 Velocity 代理（配置 `[cluster]` 时递归编排并拉起子服），并直接进入前台交互控制台查看实时日志、集群状态与输入命令。

```text
mcpm node launch [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-j`, `--java <EXECUTABLE>` | 临时覆盖 `java.executable` |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | 临时覆盖堆内存上限（`INITIAL:MAXIMUM` 同时覆盖初始堆） |
| `-G`, `--gc <COLLECTOR>` | 临时覆盖垃圾回收器（`serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon`） |
| `-p`, `--port <PORT>` | 临时覆盖 `proxy.port`（`1`–`65535`） |
| `-E`, `--extra <ARGUMENT>` | 在 `-O` 之后原样追加一个 JVM 参数 |
| `-O`, `--override <KEY=VALUE>` | 临时覆盖 `node.toml` 字段（支持 `=`、`+=`、`:=`） |
| `-A`, `--auth <API_URL>` | 临时覆盖 `authlib-injector.apiUrl` |
| `--auth-jar-policy <POLICY>` | 托管认证 JAR 策略：`auto`、`local` 或 `refresh` |
| `--mirrors <MIRROR,...>` | 下载托管 `authlib-injector` 的镜像尝试顺序 |
| `--mirror-timeout <CONNECT[:READ]>` | 托管 `authlib-injector` 下载连接与读取超时（秒） |
| `--no-cluster` | 跳过 `[cluster]` 子服编排，仅启动当前节点 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 启动 Velocity 节点（或集群）并进入交互控制台
mcpm node launch ./proxy

# 临时覆盖内存与监听端口
mcpm launch ./proxy -m 512M:1G -p 25577

# 仅启动代理自身，跳过 [cluster] 子服编排
mcpm node launch ./proxy --no-cluster

# 在集群目录内启动并聚焦指定子服
mcpm launch @lobby

# 启用 JSON 事件流输出
mcpm node launch ./proxy --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 交互控制台，展示实时日志、动态状态面板与命令输入区 |
| `console` | 重定向默认、`--console` | 文本流日志输出并从标准输入读取命令 |
| `json` | `--json` / `--format json` | 逐行刷新的 NDJSON 事件流 |

### 输出格式

#### TUI

交互终端下进入分区域交互控制台，自上而下展示：

1. **实时日志区**：持续滚动显示当前焦点节点的控制台输出与 `@` 指令回执。
2. **动态状态面板**：展示当前焦点节点的运行状态、监听端口与 `Root:` 集群拓扑树（当前监视焦点整行高亮；按 `Option+↑/↓` 或 `Alt+↑/↓` 快速在运行中子服间切换）。
3. **命令输入区**：输入 Velocity/Minecraft 控制台命令与 `@` 内置指令，并提供实时补全与语法提示。

内置指令与快捷键见 [`mcpm node attach` · 内置指令与快捷键](#内置指令与快捷键)。

#### Console

流式输出当前焦点节点的日志行（Java `stderr` 行附带 `[java stderr] ` 前缀）；可通过标准输入逐行发送控制台命令或 `@` 内置指令：

```text
[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...
[12:00:01 INFO]: Listening on /[0:0:0:0:0:0:0:0]:25577
[12:00:01 INFO]: Done (0.52s)!
```

#### JSON

每行输出一个紧凑 JSON 事件（NDJSON），结构定义如下（`State`、`ExitReason` 见 [状态监控](status.md#json) 与 [停机、强杀与等待](control.md#json)）：

```ts
type AttachEvent =
  | { event: "launch_progress"; message: string; bytes_received: number | null; bytes_total: number | null }
  | { event: "launch_warning"; kind: "jvm_override" | "cluster_auth_overridden"; message: string }
  | { event: "cluster_issue"; parent: string; route: string; target: string | null; message: string }
  | { event: "launch_starting" }
  | { event: "launched"; run_id: string; domain: "node" | "server"; server: string; route: string | null; initial_cursor: number; state: RuntimeState }
  | { event: "focus"; run_id: string; domain: "node" | "server"; server: string; route: string | null; channel: string | null; actual_channel: string; state: RuntimeState }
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
  | { event: "error"; source: string; error: { code: string; message: string } }
  | { event: "exit"; run_id: string; domain: "node" | "server"; route: string | null; exit: ExitReason }
  | { event: "detached"; run_id: string; domain: "node" | "server"; route: string | null };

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
{"event":"launched","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"initial_cursor":0,"state":{"state":"running","stage":"starting","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"focus","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"starting","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"log","seq":0,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

```json
{"event":"state","run_id":"9a1b2c3d","channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"detached","run_id":"9a1b2c3d","domain":"node","route":null}
```

### 备注

- **临时覆盖作用域**：`-j`、`-m`、`-G`、`-p`、`-E`、`-A` 与 `-O` 仅作用于本次启动。
- **集群编排**：配置 `[cluster]` 且未传 `--no-cluster` 时，先按需拉起直接 `[cluster.servers]` 子服（支持嵌套 Velocity 与共享 DAG 子服），同步 `velocity.toml` 后启动当前代理。单个子服异常时输出告警并继续启动其余健康路由，修复后执行 [`mcpm node reload`](reload.md) 补齐。
- **按 `@route` 启动子服**：在集群目录内执行 `mcpm launch @<route>` 时沿用父节点端口与 `overrideAuth` 策略并同步父节点 `velocity.toml`，随后进入以集群根节点 `Root` 为锚点的交互会话并聚焦该子服。
- **已有运行中实例**：工作区已有运行中实例时，先使用 `attach` 连接或 `stop` 停止后再启动。

---

## `mcpm node launch -D`

在后台启动托管 Velocity 节点（及可选 `[cluster]` 子服），输出启动结果后立即返回命令行，适用于脚本与自动化编排。

```text
mcpm node launch -D [OPTIONS] [PATH]
```

### 选项

支持 [`mcpm node launch`](#选项) 的全部启动配置选项，并配合以下后台控制选项：

| 选项 | 说明 |
| --- | --- |
| `-D`, `--detach` | 后台启动并直接返回 |
| `-w`, `--wait [done]` | 等待 Velocity 输出 `Done (<time>s)!` 就绪后再返回 |
| `--wait-timeout <DURATION>` | `--wait` 最长等待时长（如 `30s`、`2m`），需配合 `--wait` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 后台启动并立即返回
mcpm node launch ./proxy -D

# 后台启动并等待代理就绪（最长 60 秒）
mcpm node launch ./proxy -D -w done --wait-timeout 60s

# 后台启动集群并输出 JSON 结果
mcpm node launch ./proxy -D -w done --json

# 远端后台启动
mcpm --ssh 'ssh user@host' node launch /srv/velocity -D -w done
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
Launched node · Running · Starting (run 9a1b2c3d)
```

配合 `-w done` 等待就绪后输出：

```text
Launched node · Running · Done · waited for done (run 9a1b2c3d)
```

#### JSON

结构定义（`RuntimeState` 见 [`mcpm node launch`](#json)）：

```ts
type LaunchDetachedOutput = {
  run_id: string;
  domain: "node" | "server";
  server: string;
  route: string | null;
  initial_cursor: number;
  cursor: number;
  waited: "done" | "rcon" | null;
  channel: string | null;
  actual_channel: string | null;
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
  "run_id": "9a1b2c3d",
  "domain": "node",
  "server": "/srv/proxy",
  "route": null,
  "initial_cursor": 0,
  "cursor": 320,
  "waited": "done",
  "channel": null,
  "actual_channel": "stdin",
  "state": {
    "state": "running",
    "stage": "done",
    "chunk_progress": null,
    "rcon_status": null,
    "restarting": null,
    "exit": null
  },
  "warnings": [],
  "cluster_issues": []
}
```

### 备注

- **等待中途进程退出**：传入 `-w done` 时，若节点在到达 `Done` 前退出或崩溃，命令立即返回错误并附带退出原因。
- **后续操作**：后台启动后可通过 `mcpm node attach`、`mcpm node status`、`mcpm node logs`、`mcpm node exec` 与 `mcpm node stop` 进行管理。

---

## `mcpm node attach`

连接到运行中的 Velocity 节点或集群，查看实时日志与集群状态、在子服间切换监视焦点并交互发送控制台命令。

```text
mcpm node attach [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-n`, `--history-lines <LINES>` | 回放历史日志行数上限，默认终端高度（不可用时 `24`），`0` 为关闭 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 连接到运行中的 Velocity 节点或集群
mcpm node attach ./proxy

# 通过集群根连接并直接聚焦 lobby 子服
mcpm node attach @lobby

# 仅回放最近 50 行历史日志
mcpm attach ./proxy -n 50

# 以 NDJSON 事件流附加
mcpm node attach ./proxy --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 交互控制台，包含实时日志、动态状态面板与命令输入区 |
| `console` | 重定向默认、`--console` | 文本流日志输出与标准输入命令交互 |
| `json` | `--json` / `--format json` | 逐行刷新的 NDJSON 事件流 |

### 输出格式

#### TUI

与 [`mcpm node launch` · TUI](#tui) 一致，展示实时日志、当前焦点状态与 `Root:` 集群拓扑树，以及带实时补全提示的命令输入框。

##### 内置指令与快捷键

在集群会话中，参数留空表示当前监视焦点；显式指定集群根节点使用 `root` 或 `/`：

| 输入 / 快捷键 | 行为 |
| --- | --- |
| `@detach`、`Ctrl+D`、stdin EOF | 断开当前客户端，服务器继续后台运行 |
| `@status [target]` | 展示当前焦点、`root`/`/` 或指定子服的实时状态 |
| `@launch <target>` | 后台启动 `root`/`/` 或指定子服（集群会话可用） |
| `@stop [target]` | 向当前焦点或指定目标发送优雅停机（或取消重启） |
| `@kill [target]` | 立即强制终止当前焦点或指定目标（或取消重启） |
| `@switch <target>` | 切换焦点至 `root`/`/` 或指定运行中子服（增量补播新增日志） |
| `Option+↑/↓` / `Alt+↑/↓` | 按 `Root:` 拓扑树顺序循环切换监视焦点 |
| `@speed` | 在 TUI 中切换速率展示；Console 下输出一次快照 |
| `@debug <var> <true\|false>` | 切换界面调试变量 |
| `@@<命令>` | 原样发送以 `@` 开头的控制台命令 |
| `Ctrl+C` | 首次按下优雅停机（或取消重启）；停机中再次按下立即强杀 |

命令补全提示随 `@switch` 焦点自动切换：聚焦 Velocity 时提示代理命令（`velocity`、`shutdown`、`glist`、`send`），聚焦 Minecraft 子服时切换为 Minecraft 命令提示；`@` 指令的目标参数从实时集群拓扑动态补全。

#### Console

与 [`mcpm node launch` · Console](#console) 一致，流式输出日志行并接受标准输入命令；`@status` 在终端显示状态卡片，在重定向下以纯文本输出到 `stderr`。

#### JSON

与 [`mcpm node launch` · JSON](#json) 使用同一套 `AttachEvent` NDJSON 结构（不含 `launch_*` 准备事件），连接后依次推送 `focus`、`history_meta` 与实时 `log` / `state` / `command` / `status` / `exit` / `detached` 事件：

```json
{"event":"focus","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"history_meta","run_id":"9a1b2c3d","history_cursor":320,"incremental":false,"omitted_lines":0,"gap":null}
```

```json
{"event":"log","seq":280,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

### 备注

- **焦点切换与自动回退**：
  - 传入 `@route[/subroute...]` 时打开以集群根节点 `Root` 为锚点的全局会话并将初始焦点切至该子服（单独直连单服可直接传入子服目录路径）。
  - 传入集群根路径时，若 `Root` 已退出但仍有运行中的受管子服，自动接入第一个活跃子服。
  - 运行中当前焦点退出时，先展示退出信息，再自动切换回 `Root` 或下一个活跃子服，直至全部退出后结束会话。
- **多客户端并发**：支持多个客户端同时 `attach` 到同一节点，其他客户端触发的命令回执会标注 `Executed by another Listener`。
