# `node.toml` 配置参考

`node.toml` 是本机 Velocity 节点工作区唯一的 mcpm 托管配置文件，统一声明 Java 运行时、启动入口、进程工作目录与环境变量、Netty/JVM 参数、可选 `[authlib-injector]` 外置认证、单次启动代理命令行覆盖、条件自动重启规则以及可选的 `[cluster]` 集群编排。

[English](../../docs/node/config.md)

## 完整模板

`mcpm node new` 会生成带注释的 `node.toml`，默认仅启用 `version = 1` 与 `[entry]`。处于注释状态或省略的可选配置项不会生成任何隐式 JVM 或代理参数。

```toml
# Optional. Node configuration format version; omitted means 1.
version = 1

[java]                                # Optional table.
# executable = "java"                 # Omit to use Host default / PATH; relative paths resolve from node root.
                                      # Velocity 4.x requires Java 21+.

[entry]                               # Required table.
type = "jar"                          # "jar", "class", or "module".
path = "velocity.jar"                 # Resolved from workingDirectory (default ".").

[process]                             # Optional process environment & working directory.
# workingDirectory = "."              # Must be relative to the node workspace root.
# environment = { TZ = "Asia/Shanghai" }

[jvm]                                 # Optional flat JVM settings tailored for Netty proxy workloads.
# initialHeap = "512M"                # Emits -Xms
# maximumHeap = "1G"                  # Emits -Xmx
# maxDirectMemory = "512M"            # Emits -XX:MaxDirectMemorySize (Netty off-heap packet buffer limit)
# collector = "g1"                    # Optional: serial, parallel, g1, zgc, shenandoah, or epsilon
# alwaysPreTouch = true               # Emits +/-AlwaysPreTouch
extraArguments = [                    # Appended in order after structured JVM flags.
    # PaperMC recommended Velocity G1GC flags (uncomment with collector = "g1"):
    # "-XX:G1HeapRegionSize=4M",
    # "-XX:+UnlockExperimentalVMOptions",
    # "-XX:+ParallelRefProcEnabled",
    # "-XX:MaxInlineLevel=15",
]

# [authlib-injector]                    # Optional table. Enabling it requires apiUrl.
# apiUrl = "https://example.com/api/yggdrasil/" # Authentication API URL.
# jar = ""                              # Omit or leave empty for kacco-managed <meta-dir>/authlib-injector/authlib-injector.jar.
                                      # A nonempty path uses your JAR without hash verification or automatic replacement.
                                      # Relative JAR paths resolve from the node root, regardless of Java working directory.
# noLogFile = true                      # Console logging only; false or omission emits no property.
# mojangNamespace = "default"           # default, enabled, disabled; default delegates to the agent.
# mojangProxy = "socks://127.0.0.1:1080" # Proxy for the Mojang namespace feature only.
# legacySkinPolyfill = "default"        # default, enabled, disabled.
# debug = []                            # Options: verbose, authlib, dumpClass, printUntransformed; joined with commas.
# ignoredPackages = []                  # Additional Java package prefixes; joined with commas.
# disableHttpd = true                   # Disables built-in HTTP; affects Mojang namespace and legacy skin API support.
# httpdPort = 0                         # Integer, 0..65535; 0 selects a random port.
# noShowServerName = true               # Hides authentication server name on the Minecraft main screen.
# mojangAntiFeatures = "default"        # default, enabled, disabled.
# profileKey = "default"                # default, enabled, disabled; requires authentication server support.
# usernameCheck = "default"             # default, enabled, disabled; enabled can reject non-English usernames.

[proxy]                               # Optional per-launch CLI overrides (never modifies velocity.toml).
# port = 25577                        # Integer 1..=65535; emits --port <PORT> to override `bind` port for this run.
extraArguments = []                   # Additional Velocity CLI arguments appended after generated options.

# Conditional auto-restart rules ([[restart_on]]).
# Omit all [[restart_on]] blocks to disable auto-restart.
# Valid Velocity exit_type matchers: "crash" (default), "exit", "killed_by_user", "killed_by_kacco", "any".

# [[restart_on]]
# name = "crash-backoff"
# type = "backoff"
# exit_type = "crash"
# initial_delay = "3s"
# max_delay = "2m"
# multiplier = 2.0
# reset_after = "5m"
# max_consecutive = 5

# Optional Velocity cluster management ([cluster] and [cluster.servers]).
# Omit [cluster] to run this node as a standalone Velocity proxy.
#
# [cluster]
# portRange = "30000-31000"             # Port pool for managed servers with port = "auto"
# autoStart = true                      # Default true: launch stopped managed servers automatically
# onStop = "owned"                      # Default "owned": "keep" | "owned" | "always"
# host = "127.0.0.1"                    # Default host written to velocity.toml [servers]
# try = ["lobby"]                       # Optional connection fallback order
#
# [cluster.servers]
# lobby  = { path = "../lobby", port = "inherit" }
# game   = { path = "../game", port = "auto" }
# legacy = { address = "192.168.1.20:25565" }
```

校验时会拒绝任何未知字段。

## 字段说明

### 顶层与 `[java]`

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `version` | 整数 | 否 | 配置格式版本，必须为 `1`（省略时默认为 `1`）。 |
| `java.executable` | 字符串 | 否 | Java 可执行文件名（在应用 `process.environment` 后经 `PATH` 查找）、绝对路径，或相对节点根目录的路径；省略时使用 Host 默认值。Velocity 4.x 需要 Java 21+。 |

### `[entry]`

必填表，指定 Java 启动 Velocity 的入口：

| `type` | 必填键 | 可选键 | 说明 |
| --- | --- | --- | --- |
| `"jar"` | `path` | — | 以 `-jar <path>` 启动，路径相对 `process.workingDirectory` 解析。 |
| `"class"` | `mainClass` | — | 直接启动 `<mainClass>`（在 `jvm.extraArguments` 中提供 `-cp` / `--class-path`）。 |
| `"module"` | `module` | `mainClass` | 以 `-m <module>` 或 `-m <module>/<mainClass>` 启动。 |

除非 `jvm.extraArguments` 包含 `--disable-@files`，否则禁止在 `[entry]` 中引用实机 Java `@argfile`。

### `[process]`

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `process.workingDirectory` | 字符串 | 否 | Java 工作目录，必须为相对节点根目录的路径，默认 `.`。原生 `velocity.toml` 按此目录定位。 |
| `process.environment` | 表（`string -> string`） | 否 | 合并到 Java 进程环境的显式环境变量覆盖；变量名不得为空或包含 `=`。 |

### `[jvm]`

面向 Netty 代理负载设计的扁平 JVM 配置表。结构化参数按以下顺序生成，随后原样追加 `jvm.extraArguments`（不做 Shell 展开）：

| 键 | 类型 | 生成的参数 | 说明 |
| --- | --- | --- | --- |
| `jvm.initialHeap` | 字符串 | `-Xms<VALUE>` | 初始堆内存（如 `"512M"`）。 |
| `jvm.maximumHeap` | 字符串 | `-Xmx<VALUE>` | 最大堆内存（如 `"1G"`）。 |
| `jvm.maxDirectMemory` | 字符串 | `-XX:MaxDirectMemorySize=<VALUE>` | 限制 Netty 堆外数据包缓冲区内存。 |
| `jvm.collector` | 字符串 | `-XX:+Use<GC>` | 可选值：`serial`、`parallel`、`g1`、`zgc`、`shenandoah`、`epsilon`。 |
| `jvm.alwaysPreTouch` | 布尔值 | `-XX:+AlwaysPreTouch` / `-XX:-AlwaysPreTouch` | 为 `true` 时在启动阶段预触碰堆内存页。 |
| `jvm.extraArguments` | 字符串数组 | 原样追加 | 数组中的每个元素对应一个独立 argv 参数。 |

### `[authlib-injector]`

可选的第三方 Yggdrasil 外置认证表。生成的 `-javaagent` 与 `-Dauthlibinjector.*` 参数追加在 `jvm.extraArguments` 之后。

| 键 | 类型 | 说明 |
| --- | --- | --- |
| `authlib-injector.apiUrl` | 字符串（启用该表时必填） | 认证服务器 API 地址。 |
| `authlib-injector.jar` | 字符串 | 省略或留空时由 mcpm 托管至 `.mcpm/authlib-injector/authlib-injector.jar`（启动时执行 SHA-256 校验与按需下载/修复）；非空路径使用自定义 JAR，相对路径固定以节点根目录解析（不受 `process.workingDirectory` 影响），不做摘要校验或自动替换。 |
| `authlib-injector.noLogFile` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.noLogFile`；为 `false` 或省略时不输出。 |
| `authlib-injector.mojangNamespace` | 字符串 | `default`、`enabled` 或 `disabled`。 |
| `authlib-injector.mojangProxy` | 字符串 | 仅用于 Mojang 命名空间特性的代理地址。 |
| `authlib-injector.legacySkinPolyfill` | 字符串 | `default`、`enabled` 或 `disabled`。 |
| `authlib-injector.debug` | 字符串数组 | 逗号拼接选项（如 `["verbose", "authlib"]`）。 |
| `authlib-injector.ignoredPackages` | 字符串数组 | 逗号拼接额外忽略的 Java 包前缀。 |
| `authlib-injector.disableHttpd` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.disableHttpd`。 |
| `authlib-injector.httpdPort` | 整数（`0`–`65535`） | 内置 HTTP 端口（`0` 表示随机端口）。 |
| `authlib-injector.noShowServerName` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.noShowServerName`。 |
| `authlib-injector.mojangAntiFeatures` | 字符串 | `default`、`enabled` 或 `disabled`。 |
| `authlib-injector.profileKey` | 字符串 | `default`、`enabled` 或 `disabled`。 |
| `authlib-injector.usernameCheck` | 字符串 | `default`、`enabled` 或 `disabled`。 |

校验与行为规则：

- 启用 `[authlib-injector]` 时必须提供非空 `apiUrl`。
- 若 `jvm.extraArguments` 中重复配置同一 `-Dauthlibinjector.<key>` 属性或重复指向 `authlib-injector` 的 `-javaagent:`，会在启动与下载前直接报错拒绝。
- mcpm 不检查 `apiUrl` 网络连通性，也不会修改 `velocity.toml`（如 `online-mode`）。

### `[proxy]`

单次启动生效的 Velocity 命令行选项，仅作用于 Java 启动命令行，不会修改 `velocity.toml`：

| 键 | 类型 | 生成的参数 | 说明 |
| --- | --- | --- | --- |
| `proxy.port` | 整数（`1`–`65535`） | `--port <PORT>` | 为本次启动覆盖 `velocity.toml` 中的 `bind` 端口。 |
| `proxy.extraArguments` | 字符串数组 | 原样追加 | 附加 Velocity 启动参数（如 `["--haproxy-protocol"]`），追加在 `--port` 之后。 |

### `[cluster]` 与 `[cluster.servers]`

可选的同 Host 声明式集群拓扑配置。省略 `[cluster]` 时节点作为单实例 Velocity 运行。

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `cluster.portRange` | 字符串 | 无 | 逗号分隔的单端口与闭区间（如 `"30000,30002,30010-30100"`），解析时去重合并为有序端口池供 `port = "auto"` 使用；任一子服使用 `port = "auto"` 且未配置子服级 `portRange` 时必填。 |
| `cluster.autoStart` | 布尔值 | `true` | 已停止受管子服的默认行为：`true` 自动拉起；`false` 仅复用已在运行的子服。 |
| `cluster.onStop` | 字符串 | `"owned"` | 父 Velocity 优雅停机时的默认子服关停策略：`"keep"`、`"owned"` 或 `"always"`。 |
| `cluster.host` | 字符串 | `"127.0.0.1"` | 受管子服写入 `velocity.toml` `[servers]` 时的默认连接主机（IPv6 地址自动加方括号）。 |
| `cluster.try` | 字符串数组 | 无 | 可选的 `[servers].try` 连接回退顺序，每项均须存在于 `[cluster.servers]`；省略时保留 `velocity.toml` 既有 `try`（并过滤掉不存在的路由键）。 |

`[cluster.servers]` 以 Velocity 路由名为键，支持两类子服声明：

- **受 mcpm 管理的本机工作区**（同一 Host 上的 Minecraft 服务端或嵌套 Velocity 节点；不支持 Remote workspace）：
  - `path`（必填）：工作区路径，相对路径以当前节点根目录为基准解析。
  - `port`（必填，无隐式默认值）：`"inherit"`（复用运行中端口，或按子服静态配置端口启动）、`"auto"`（复用运行中端口，或从有效 `portRange` 分配空闲端口）或显式整数 `1`–`65535`（要求运行于或拉起于该固定端口）。
  - 可选子服级覆盖：`autoStart`、`onStop`、`host`、`portRange`。
- **外部端点**（不受 mcpm 管理的网络地址，不参与拉起、端口分配与关服控制）：
  - `address`（必填）：`host:port`（或 `[ipv6]:port`），直接写入 `velocity.toml` `[servers]`。

校验与行为规则：

- 路由键名不得为空、不得为保留名 `try` 或 `root`（大小写不敏感），且同层不得存在仅 ASCII 大小写不同的重复键。
- 同一 `[cluster.servers]` 下多个键指向同一规范工作区路径时，其生效的 `port`、`onStop` 以及（当 `port = "auto"` 时）有效 `portRange` 策略必须一致。
- `onStop` 策略仅在父节点**优雅停机**（`mcpm stop`、`@stop`、`Ctrl+C` 或取消待执行重启）时触发：
  - `"keep"`：放生，不对子服做任何操作。
  - `"owned"`：仅当该子服由当前父 Velocity 运行实例亲手拉起时，向其发送优雅停机指令。
  - `"always"`：无论该受管子服由谁启动，只要仍在运行，均向其发送优雅停机指令。
  - `mcpm kill`、父代理异常崩溃以及 `[[restart_on]]` 自动重启均**不会**关停集群子服。

## CLI 快捷参数与覆盖

`[java]`、`[jvm]`、`[authlib-injector]`、`[proxy]` 下的所有结构化字段均可在 [`launch`](operations.md#mcpm-node-launch) 时通过 `-O KEY=VALUE` 临时覆盖，或在 [`node init`](setup.md#mcpm-node-init) 时通过 `-c KEY=VALUE` 写入初始模板。常用项提供快捷选项：

| CLI 选项 | 对应 `node.toml` 字段 | 行为 |
| --- | --- | --- |
| `-j`, `--java <EXECUTABLE>` | `java.executable` | 指定 Java 可执行文件。 |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | `jvm.initialHeap` / `jvm.maximumHeap` | 设置 `jvm.maximumHeap`；使用 `INITIAL:MAXIMUM` 时同时设置初始堆与最大堆。 |
| `-G`, `--gc <COLLECTOR>` | `jvm.collector` | 指定垃圾回收器（`serial`、`parallel`、`g1`、`zgc`、`shenandoah`、`epsilon`）。 |
| `-E`, `--extra <ARGUMENT>` | `jvm.extraArguments` | 在 `-O` 列表操作之后原样追加一个 JVM 参数。 |
| `-A`, `--auth <API_URL>` | `authlib-injector.apiUrl` | 指定 `authlib-injector` 认证 API 地址。 |
| `-p`, `--port <PORT>` | `proxy.port` | 指定 Velocity `--port` 端口覆盖（`1`–`65535`）。 |
| `-O`, `--override <KEY=VALUE>` | `[java]`、`[jvm]`、`[authlib-injector]`、`[proxy]` 下任意字段 | `=` 设置标量或向列表追加；`+=` / `+` 追加列表项；`:=` 替换或清空列表。 |

同一标量字段在单次调用中（含快捷选项与 `-O`）只能设置一次。

## 条件自动重启（`[[restart_on]]`）

省略全部 `[[restart_on]]` 块即禁用自动重启。配置后，Java 进程退出时会自上而下依次求值，首条匹配的规则决定执行 `restart`（默认）或 `stop`。

### 支持的策略类型

| `type` | 主要字段 | 行为 |
| --- | --- | --- |
| `"simple"` | `exit_type`、`exit_codes`、`max_runs`、`window`、`delay`、`action` | 固定延迟（默认 `5s`）重启，可选滑动时间窗口内的最大次数限制。 |
| `"backoff"` | `exit_type`、`exit_codes`、`initial_delay`、`max_delay`、`multiplier`、`reset_after`、`max_consecutive`、`action` | 连续崩溃按指数退避延长等待时间，运行稳定超过 `reset_after` 后重置计数。 |
| `"custom"` | `condition`（CEL 布尔表达式）、`delay`、`action` | 根据退出事件与历史记录求值 CEL 表达式。 |

每条规则可指定唯一的 `name`（默认 `#1`、`#2` 等）与 `action`（`"restart"` 或 `"stop"`）。

### Velocity 退出分类与有效 `exit_type`

Velocity 仅根据进程级退出状态进行分类：

| 退出结果 | 分类（`exit_type`） | 含义 |
| --- | --- | --- |
| 退出码 `0` | `"exit"` | 正常关停（例如通过 `shutdown`、`end` 或 `mcpm stop`）。 |
| 非零退出码或非 `SIGKILL` 信号 | `"crash"` | 异常终止或启动配置错误退出。 |
| 通过 `mcpm kill` / `@kill` 强杀 | `"killed_by_kacco"`（别名 `"killed_by_mcpm"`） | 由 mcpm 主动强制终止。 |
| 外部 `SIGKILL`（信号 `9`） | `"killed_by_user"` | 被外部进程终止（如手动 `kill -9` 或 Linux OOM Killer）。 |

`node.toml` 允许的 `exit_type` 匹配项（支持单个字符串或数组，默认 `"crash"`）：

- `"crash"`
- `"exit"`
- `"killed_by_user"`
- `"killed_by_kacco"`（兼容别名 `"killed_by_mcpm"`）
- `"any"`

Minecraft 崩溃报告专属匹配项（`"watchdog"` 与 `"other_crash"`）会在校验 `node.toml` 时直接报错拒绝。

## 与原生 Velocity 文件的分工

mcpm 负责 `node.toml` 与 `.mcpm/node.json`，原生代理配置由 Velocity 自行管理：

- **单实例节点（未配置 `[cluster]`）**：`mcpm node new`、`mcpm node init` 与 `launch` 不会创建或改写 `velocity.toml` 或 `forwarding.secret`；Velocity 会在首次启动时按当前版本的 `config-version` 原生生成。
- **集群节点（已配置 `[cluster]`）**：执行 `launch` 与 `reload` 时，若 `velocity.toml` 尚不存在且 `[entry]` 为 `type = "jar"`，mcpm 会从 JAR 内提取 `default-velocity.toml`（并清空其中的示例 `[servers]` 与 `[forced-hosts]` 表）作为底本；随后仅更新 `.mcpm/cluster-routes.json` 记录的托管路由键（若与用户手写的 `[servers]` 键发生大小写不敏感冲突则拒绝覆盖），并将 `[servers].try` 收敛为最终存在的路由键。`forwarding.secret` 仍由 Velocity 原生生成。
- **只读检查**：`node info` 容错读取 `<workingDirectory>/velocity.toml`，仅展示 `bind`、`player-info-forwarding-mode`、`[servers]` 子服名、`try` 顺序以及 `forwarding-secret-file`（默认 `forwarding.secret`）在工作区根目录内的存在状态（`present`、`missing` 或 `outside workspace`；Raw 下为 `outside_workspace`）。密钥文件内容绝不被读取或输出。配置了 `[cluster]` 时，Console 模式下的 `info` 还会展示集群默认策略与直接子服静态摘要。
- **`status` 端口回退**：当 `proxy.port` 与 `proxy.extraArguments` 均未指定端口时，`status` 读取 `<workingDirectory>/velocity.toml` 中的 `bind` 作为计划代理端口。
- **启动覆盖不落盘**：`proxy.port` 与 `-p` 仅在 Java 启动命令行传入 `--port <PORT>`，不修改 `velocity.toml`。
