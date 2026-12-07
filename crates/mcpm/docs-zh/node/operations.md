# 日常运维（`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`）

用于启动、交互连接、状态观测、热重载与脚本化控制托管 Velocity 代理节点及集群的运维命令。

本页所有命令均支持两种等价调用方式：

- **显式节点命令（`mcpm node <命令>`）**：严格要求目标为 Velocity 节点工作区，仅暴露适用于节点的选项。
- **顶层自动路由（`mcpm <命令>`）**：自动识别目标 Host 目录是 Minecraft 服务端还是 Velocity 节点；若对 Velocity 节点传入 Minecraft 专属选项（如 `--world`、`-c`/`--communication`、`-w rcon`、`-r`/`--require-rcon` 或 `-u rcon`），会明确报错拒绝；同样，对 Minecraft 服务端使用 Velocity 专属命令/选项（`reload`、`--no-cluster`、`--no-graph`、`status -d`/`--dynamic`、`stop -w all`）也会明确报错拒绝。

运维命令使用位置参数 `[PATH]` 指定目标工作区（仅 `exec` 使用 `-s` / `--server <PATH>`；均默认 `.`），在集群节点目录内支持 `@route[/subroute...]` 静态拓扑子节点选择器（不要求沿途父级 Velocity 节点处于运行态），并继承全局选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs`（见[总览](../README.md#通用选项)）。

[English](../../docs/node/operations.md)

---

## `mcpm node launch`

读取 [`node.toml`](config.md)，校验 Java 与启动参数，以后台独立进程启动 Velocity，并默认进入交互控制台（在 Inline TUI 模式下会在实时日志与输入框之间展示带边框的动态状态面板）。

```text
mcpm node launch [OPTIONS] [PATH]
```

若该工作区已有运行中的实例，`launch` 会报错；请先 `attach` 或停止旧实例。

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-j`, `--java <EXECUTABLE>` | 本次启动临时覆盖 `java.executable`。 |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | 临时覆盖 `jvm.maximumHeap`（传入 `INITIAL:MAXIMUM` 时同时覆盖 `jvm.initialHeap`）。 |
| `-G`, `--gc <COLLECTOR>` | 临时覆盖 `jvm.collector`（`serial`、`parallel`、`g1`、`zgc`、`shenandoah`、`epsilon`）。 |
| `-p`, `--port <PORT>` | 临时覆盖 `proxy.port`（`1`–`65535`）；向 Velocity 传入 `--port <PORT>`，不修改 `velocity.toml`。 |
| `-E`, `--extra <ARGUMENT>` | 在 `-O` 列表操作之后原样追加一个 JVM 参数。 |
| `-O`, `--override <KEY=VALUE>` | 临时覆盖 `node.toml` 中任意字段（`=` 设置标量或向列表追加；`+=`/`+` 追加；`:=` 替换或清空列表）。 |
| `-A`, `--auth <API_URL>` | 本次启动临时覆盖 `authlib-injector.apiUrl`。 |
| `--auth-jar-policy <POLICY>` | 托管认证 JAR 策略（`auto`、`local` 或 `refresh`）；仅在启用 `[authlib-injector]` 且使用托管 JAR 时可用。 |
| `--mirrors <MIRROR1,MIRROR2,...>` | 下载托管 `authlib-injector` 时按顺序尝试的镜像/下载源（逗号分隔），覆盖本次启动中 Host 的 `backend/download.toml` 顺序。 |
| `--mirror-timeout <CONNECT[:READ]>` | 托管 `authlib-injector` 下载的连接与读取超时（正整数秒；仅填 `CONNECT` 时 `READ` 为其 3 倍）。 |
| `--no-cluster` | 跳过 `[cluster]` 子服编排，仅启动当前 Velocity 节点（对 Minecraft 服务端报错拒绝）。 |
| `-D`, `--detach` | 后台启动，打印运行 ID 后立即返回。 |
| `-w`, `--wait [done]` | 配合 `-D`，等待 Velocity 输出 `Done (<time>s)!` 后再打印运行 ID 并返回。 |
| `--wait-timeout <DURATION>` | `--wait` 的最长等待时长（如 `30s`、`2m`、`500ms`）；要求配合 `--wait`。 |
| `--no-ui` | 使用 Console/Raw 输出，不启用 Inline TUI。 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`）。 |

### 示例

```sh
mcpm node launch ./proxy
mcpm launch ./proxy -m 512M:1G -p 25577
mcpm node launch ./proxy -D -w done
mcpm --ssh 'ssh user@host' node launch /srv/velocity -D -w done
```

### 行为说明

- **临时覆盖不落盘**：`-j`、`-m`、`-G`、`-p`、`-E`、`-A` 与 `-O` 仅作用于本次启动，不改写 `node.toml` 或 `velocity.toml`。
- **外置认证（`authlib-injector`）**：在 `node.toml` 或通过 `-A` 启用 `[authlib-injector]` 时，mcpm 按配置检查手动 `jar` 或按 `--auth-jar-policy`（`auto` 自动校验修复、`local` 禁止下载、`refresh` 强制更新最新构建）与 `--mirrors`/`--mirror-timeout` 管理 `.mcpm/authlib-injector/authlib-injector.jar`，并在下载与启动前拦截重复的 `-javaagent:` 或 `-Dauthlibinjector.*` 参数。
- **命令通道**：Velocity 代理始终通过 Java `stdin` 发送命令（不启用 RCON）。
- **集群递归编排**：当 `node.toml` 配置了 `[cluster]` 且未传入 `--no-cluster` 时，`launch` 先校验本节点状态与端口，再单层递归校验并拉起直接 `[cluster.servers]` 子服（支持多层嵌套 Velocity 与共享 DAG 子服并自动拦截环路），随后同步 `velocity.toml` 与 `.mcpm/run/cluster-state.json` 并启动当前 Velocity。每个被拉起的子服仍作为完全独立的托管进程运行，并在运行状态中记录 `cluster` 来源。单个子服启动失败时不回滚已启动的兄弟子服，而是在 stderr 输出非致命集群告警；修复后执行 `reload` 即可幂等补齐。
- **按 `@route` 启动子服**：在集群目录内运行 `mcpm launch @<route>`（或针对嵌套 Velocity 子节点运行 `mcpm node launch @<subnode>`）会遵循父节点 `[cluster]` 端口策略并同步父节点 `velocity.toml`（即使父节点当前已停止也可执行，仅在父节点处于 `Stopping`/`Killing`/`Restarting` 瞬态时拦截）；未传 `-D` 时自动进入以集群根节点 `Root` 为锚点的全局 `attach` 会话并聚焦该子服。
- **启动进度**：准备阶段（读取 `node.toml`、检查 Java、编排集群子服、拉起进程）的进度输出到 stderr，不污染 stdout；准备阶段按 `Ctrl+C` 会在启动 Java 前取消。

---

## `mcpm node attach`

连接到正在运行的 Velocity 节点或集群，查看实时日志与状态、在子服间热切换监视焦点并交互发送控制台命令。

```text
mcpm node attach [OPTIONS] [PATH]
```

- 传入 `@route[/subroute...]` 时打开以集群根节点 `Root` 为锚点的全局 `attach` 会话，并将初始焦点切至目标子服（单独直连单服请传入普通路径，如 `./lobby`）。
- 传入集群根路径时，若 `Root` 已退出但仍有未关闭的受管子服，自动接入 `Root:` 拓扑树中第一个未关闭子服；仅当 `Root` 与全部受管子服均已关闭时报错退出。
- 运行中任意当前监视的服务器退出（包括 `Ctrl+C`、`@stop`、`@kill`、崩溃或控制台停服）时，先输出其 `Exit` 报告卡，再自动退回至 `Root`（若 `Root` 仍未关闭），否则按 `Root:` 拓扑树自上而下 DFS 切入下一个未关闭的受管子服，直至全部关闭后退出。

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-n`, `--history-lines <LINES>` | 连接或切换焦点时回放的历史日志行数上限；默认终端高度（不可用时 `24`），传 `0` 禁用回放。 |
| `--no-ui` | 使用 Console/Raw 输出，不启用 Inline TUI。 |
| `--input-height <LINES>` | TUI 输入区初始高度（最小 `3`，默认 `4`）。 |

### 内置指令与信号

在 Velocity 集群会话中，**参数留空统一表示当前监视焦点**，显式指定集群根节点使用 `root` 或 `/`（`root` 为 `node.toml` `[cluster.servers]` 保留关键字）：

| 输入 | 行为 |
| --- | --- |
| `@detach`、`Ctrl+D`、stdin EOF | 断开当前客户端连接，服务器继续在后台运行。 |
| `@status [target]` | 以带框 `Status` 卡片（Raw 模式输出至 stderr）展示当前监视焦点（留空）、`root`/`/` 或指定子服的实时状态。 |
| `@launch <target>` | 异步在后台启动 `root`/`/` 或指定子服，遵循集群端口与路由策略（仅 Velocity 集群会话可用）。 |
| `@stop [target]` | 留空时向当前监视焦点发送优雅停机（或取消自动重启）；指定 `root`/`/` 或子服时异步向该目标发送优雅停机。 |
| `@kill [target]` | 留空时强杀当前监视焦点（或取消自动重启）；指定 `root`/`/` 或子服时异步强杀该目标。 |
| `@switch <target>` | 热切换监视焦点至 `root`/`/` 或指定运行中子服（仅 Velocity 集群会话可用）。切回曾浏览过的实例时仅增量补播离开期间的新增日志（最多 `history_lines` 行），零重复刷屏。 |
| `Option+↑/↓`（macOS）/ `Alt+↑/↓`（Windows/Linux） | 在 TUI 集群会话中按 `Root:` 拓扑树顺序快速上下循环切换至其他未关闭的服务器（仅 Velocity 集群会话可用）。 |
| `@speed` | 在 TUI 中切换精简/完整速率展示；在 Console/Raw 下输出单次快照。 |
| `@debug <var> <true\|false>` | 切换界面显示调试变量。 |
| `@@<命令>` | 将内置指令名按原样文本发送到当前监视焦点。 |
| `Ctrl+C` | 首次按下向当前监视焦点发送优雅停机（或取消其待执行的自动重启）；停机期间再次按下立即强杀该焦点进程。 |

支持多客户端同时连接；命令按序执行，其他客户端触发的回执会标注 `Executed by another Listener`。

在 Inline TUI 模式下，Velocity 集群 `attach` 会在实时日志与输入框之间默认展示**带边框的动态状态面板**（自上而下顺序：**日志 → 重启倒计时（如存在） → 动态状态面板 → 输入框**）：

- 面板按内容自然伸展（不设人为半屏上限，仅受终端实际可用高度约束；超长集群自动围绕高亮监视行滚动）。
- 上半部分详情块跟随当前监视焦点展示；下半部分 `Root:` 拓扑树以整行高亮背景标注当前监视的节点（聚焦子服时，`Root:` 标题行右侧附带根代理紧凑状态摘要）。

### 命令提示（Inline TUI）

在 Inline TUI 模式下，输入非空文本时会展示命令补全与语法提示：

- **内置 `@` 指令**：`@detach`、`@status [target]`、`@launch <target>`、`@stop [target]`、`@kill [target]`、`@switch <target>`、`@speed`、`@debug`，目标参数（`root`、`/` 及受管子服路由）实时从集群状态快照动态补全。
- **宿主控制台命令**：随 `@switch` 焦点自动热切换——聚焦 Velocity 节点时提供固定控制台提示（`velocity`、`shutdown`、`glist`、`send`，自动识别并去除前导 `/`），聚焦 Minecraft 子服时自动切换为 Minecraft `help` / `gamerule` 提示。

---

## `mcpm node status`

只读查询 Velocity 节点当前的生命周期状态、进程信息、代理端口监听核验、Java TCP 监听地址与在线监听器数量。

```text
mcpm node status [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-d`, `--dynamic` | 持续轮询并以内联 TUI（或 Console/Raw 流）动态展示 Velocity 与集群状态（仅限 Velocity 节点；对 Minecraft 服务端报错拒绝）。 |
| `--interval <DURATION>` | 两次动态状态轮询完成后的固定间隔（默认 `1s`，最小 `100ms`；要求配合 `-d`/`--dynamic`）。 |
| `--no-ui` | 在 `-d`/`--dynamic` 模式下禁用内联 TUI，改为 Console 时间戳快照流。 |
| `--no-graph` | 跳过 `[cluster]` 拓扑遍历，仅输出当前 Velocity 节点的单实例状态（对 Minecraft 服务端报错拒绝）。 |
| `-H`, `--headers` | 在 Raw 模式下输出表头（`--dynamic` 模式仅在首帧输出）；Console/TUI 下忽略。 |

### 示例

```sh
mcpm node status ./proxy
mcpm node status ./proxy -d --interval 500ms
mcpm status ./proxy --no-graph
mcpm status ./proxy --raw --headers
mcpm --ssh 'ssh user@host' node status /srv/velocity
```

### 动态状态模式（`-d`, `--dynamic`）

传入 `-d`/`--dynamic` 后，mcpm 在每次查询完成后按固定延迟 `--interval`（默认 `1s`，最小 `100ms`）持续轮询 `status.query`：

- **TUI 模式（TTY 默认）**：不加外框，直接以与静态 `mcpm status` 一致的原样排版在自适应高度的内联视口中原地刷新（不切入备用屏幕，保留终端上方已有历史输出；高度随节点与 `[cluster]` 行数自然伸展直至终端可用高度，超出时支持滚动），首行仅显示最近刷新时间与周期：
  - `q` / `Esc` / `Ctrl+C`：退出动态监控并保持 Velocity 在后台运行（不会触发关服）。
  - `a`：干净清理内联视口后直接切入集群交互控制台（优先聚焦 `Root`，若 `Root` 已退出则切入第一个未关闭的受管子服）。
  - `r`：立即手动刷新一次状态。
  - `Up` / `Down` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End`：当集群拓扑超出终端可用高度时滚动列表。
- **Console 模式（TTY 下传入 `--no-ui`）**：以分隔线和时间戳连续输出 Console 状态快照，直至按下 `Ctrl+C`。
- **Raw 模式（`--raw` 或非 TTY stdout）**：按空行分隔连续输出 TSV 帧（17 列集群表，或在 `--no-graph` 下为 13 列单实例行），`-H`/`--headers` 仅在首帧输出表头，遇到 `Ctrl+C` 或下游管道关闭时干净退出。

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

### Raw 输出（单实例模式）

未配置 `[cluster]` 或传入 `--no-graph` 时，`--raw` 或 stdout 重定向输出单行 13 列 TSV（`-H`/`--headers` 附加表头行）：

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
| 13 | `origin` | `direct` 或 `cluster:<route>@<parent_path>#<parent_run_id>`（`no_managed_run` 时为空） |

### 集群拓扑模式

当 `node.toml` 配置了 `[cluster]` 且未传入 `--no-graph` 时，`status` 按需只读 DFS 遍历集群拓扑：

- **Console 模式**：先展示根 Velocity 自身单节点状态块，随后输出 `Root:` 树形拓扑图，逐条显示路由名、Loader 徽章、运行态与阶段、地址与端口策略标签（`(inherit)` / `(auto)` / `(<port>)`）以及状态标记：
  - `[owned]` / `[keep]` / `[always]`：受管子服生效的 `onStop` 关服策略。
  - `[shared]` / `[shared ↑]`：DAG 共享子服的首次展开节点与后续折叠引用。
  - `[drift: <detail>]`：子服实时计划地址与父节点 `velocity.toml` 路由不一致。
  - `[cycle]`：目标路径已位于当前 DFS 祖先链中。
  - `[offline]`：受管子服当前未运行。
  - `[error: <detail>]`：子服路径或工作区元数据无法检查。
- **Raw 模式（`--raw [-H]`）**：输出统一 17 列单表 TSV，**第 1 行固定为根 Velocity 自身**（`parent_path` 与 `route` 为空），后续行为 DFS 遍历顺序的子服边：

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
```

`flag` 取值为 `ok`、`shared`、`cycle`、`drift`、`offline` 或 `error`。

---

## `mcpm node reload`

单层重载 Velocity 代理与直接集群子服（支持 `mcpm reload` 与 `mcpm node reload`）。严格限定 Velocity 节点工作区，对 Minecraft 服务端执行将返回领域不匹配错误。

```text
mcpm node reload [OPTIONS] [PATH]
mcpm reload [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `--no-start` | 仅复用已在运行的 `[cluster.servers]` 子服并同步路由，不拉起已停止子服。 |

### 示例

```sh
mcpm node reload ./proxy
mcpm reload ./proxy --no-start
```

### 行为说明

- **单实例节点（未配置 `[cluster]`）**：要求 Velocity 当前处于运行态，直接向其 `stdin` 投递 `velocity reload`。
- **集群节点（已配置 `[cluster]`）**：仅对齐**直接** `[cluster.servers]` 子服（绝不向下级联 `reload` 子 Velocity），同步更新 `velocity.toml` 与 `.mcpm/run/cluster-state.json`（从配置中移除的子服同步移出关服账本，不再随父节点关停），若本节点当前正在运行则向其发送 `velocity reload`。非致命子服异常输出至 stderr，不影响其余健康路由。
- **Raw 输出**：stdout 输出确定性 8 列 TSV（`mode`、`proxy_reloaded`、`route`、`action`、`address`、`target`、`domain`、`run_id`），其中 `mode` 为 `single` 或 `cluster`，`action` 为 `reloaded`、`synced`、`started`、`reused`、`skipped`、`external` 或 `failed`；非致命告警统一写入 stderr。

---

## `mcpm node logs`

只读查看或实时跟随 Velocity 控制台输出，支持读取最近一次已退出运行的留存日志。

```text
mcpm node logs [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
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
mcpm node stop [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-w`, `--wait <MODE>` | 等待模式：`all`（默认，等待当前 Velocity 节点及所有按 `onStop` 策略被级联关停的集群子节点退出）、`self`（仅等待当前 Velocity 节点进程退出）或 `none`（派发 `shutdown` 后立即返回）。 |
| `-W`, `--no-wait` | `--wait none` 的简写：派发 `shutdown` 后立即返回，不等待进程退出；与 `-w`、`-t`、`--kill-on-timeout` 互斥。 |
| `-t`, `--timeout <DURATION>` | 全局最大等待时长（如 `30s`、`2m`、`1m30s`、`500ms` 或纯秒数 `30`）；与 `-W` 及 `-w none` 互斥。 |
| `--kill-on-timeout` | 超过 `--timeout` 后对仍未退出的目标升级为强杀；要求配合 `-t`。 |

### 示例

```sh
mcpm node stop ./proxy
mcpm stop ./proxy -w self
mcpm node stop ./proxy -t 60s --kill-on-timeout
```

### 行为说明

- **实时等待提示与脱离**：等待期间在终端 stderr 动态展示当前正在等待退出的服务器，完成后自动清除并在 stdout 输出简洁结果（不展开已正常退出的子服明细）。按 `Ctrl+C` 以退出码 `130` 停止等待并退出客户端，后台已触发的停机继续完成，不会升级为强杀。
- **幂等与续接**：节点（以及 `all` 模式下被级联关停的子节点）已停止或无托管运行记录时以 `0` 退出；若根节点刚退出而子节点仍在停机中，再次运行 `stop -w all` 会续接等待剩余子节点退出。
- **集群子服关服策略**：配置了 `[cluster]` 的 Velocity 节点优雅停机（或取消待执行自动重启）退出时，按记录的 `onStop` 策略向直接受管子服投递优雅停机指令（`keep` 保持继续运行、`owned` 仅关闭当前父运行实例亲手拉起的子服、`always` 关闭任意运行中的受管子服）。`[[restart_on]]` 自动重启不会关停子服。
- **超时与未退出列表**：超过 `--timeout` 且未传入 `--kill-on-timeout` 时，命令失败并在 stderr 逐条列出所有尚未成功退出的服务器；传入 `--kill-on-timeout` 时，在 stderr 列出超时目标并升级强杀（若根 Velocity 自身超时被强杀，遵循强杀不连带子服规则并在 stderr 提示）。

---

## `mcpm node kill`

立即强制终止托管 Java 进程或取消待执行的自动重启。

```text
mcpm node kill [OPTIONS] [PATH]
```

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
| `-W`, `--no-wait` | 派发强杀后立即返回，不等待最终退出收据。 |

进程已退出或无托管运行记录时幂等返回 `0`。强杀 Velocity 节点不会关停其 `[cluster]` 子服。

---

## `mcpm node wait`

事件驱动只读等待 Velocity 节点到达目标生命周期状态。

```text
mcpm node wait [OPTIONS] -u <done|exited> [PATH]
```

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已登记的 Velocity 节点目录、Remote workspace 或 `@route[/subroute...]` 集群子节点，默认 `.`。 |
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
