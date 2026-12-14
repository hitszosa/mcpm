# `node.toml` 配置参考

`node.toml` 是本机 Velocity 节点工作区的 mcpm 托管配置文件，统一声明 Java 运行时、启动入口、进程工作目录与环境变量、JVM 参数、可选外置认证（`[authlib-injector]`）、单次启动代理参数、条件自动重启规则（`[[restart_on]]`）以及可选的集群编排（`[cluster]`）。

[English](../../docs/node/config.md)

## 完整模板

`mcpm node new` 生成带注释的 `node.toml`，默认启用 `version = 1` 与 `[entry]`。可用 [`mcpm node config validate`](config-cli.md#mcpm-node-config-conf-validate) 校验配置，或用 [`mcpm node config schema`](config-cli.md#mcpm-node-config-conf-schema) 查询完整字段。

```toml
version = 1

[java]
# executable = "java"                 # Velocity 4.x 需要 Java 21+

[entry]
type = "jar"                          # "jar" | "class" | "module"
path = "velocity.jar"

[process]
# workingDirectory = "."
# environment = { TZ = "Asia/Shanghai" }

[jvm]
# initialHeap = "512M"
# maximumHeap = "1G"
# maxDirectMemory = "512M"
# collector = "g1"                    # "serial" | "parallel" | "g1" | "zgc" | "shenandoah" | "epsilon"
# alwaysPreTouch = true
extraArguments = []

# [authlib-injector]
# apiUrl = "https://example.com/api/yggdrasil/"
# jar = ""
# noLogFile = true
# mojangNamespace = "default"         # "default" | "enabled" | "disabled"
# mojangProxy = "socks://127.0.0.1:1080"
# legacySkinPolyfill = "default"
# debug = []                          # "verbose" | "authlib" | "dumpClass" | "printUntransformed"
# ignoredPackages = []
# disableHttpd = true
# httpdPort = 0
# noShowServerName = true
# mojangAntiFeatures = "default"
# profileKey = "default"
# usernameCheck = "default"

[proxy]
# port = 25577
extraArguments = []

# [[restart_on]]
# name = "crash-backoff"
# type = "backoff"                    # "simple" | "backoff" | "custom"
# exit_type = "crash"                 # "crash" | "exit" | "killed_by_user" | "killed_by_kacco" | "any"
# initial_delay = "3s"
# max_delay = "2m"
# multiplier = 2.0
# reset_after = "5m"
# max_consecutive = 5

# [cluster]
# portRange = "30000-31000"
# autoStart = true
# overrideAuth = false
# onStop = "owned"                    # "keep" | "owned" | "always"
# host = "127.0.0.1"
# try = ["lobby"]
#
# [cluster.servers]
# lobby  = { path = "../lobby", port = "inherit" }
# game   = { path = "../game", port = "auto" }
# legacy = { address = "192.168.1.20:25565" }
```

---

## 顶层与 `[java]`

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `version` | 整数 | 否 | 配置格式版本，当前为 `1`（默认 `1`） |
| `java.executable` | 字符串 | 否 | Java 可执行文件名、绝对路径或相对节点根目录路径；省略时使用 Host 默认值 |

---

## `[entry]`

必填表，指定 Java 启动 Velocity 的入口，支持三种形态：

```toml
# 1. JAR 入口
[entry]
type = "jar"
path = "velocity.jar"

# 2. 主类入口（配合 jvm.extraArguments 传入 -cp）
[entry]
type = "class"
mainClass = "com.velocitypowered.proxy.Velocity"

# 3. 模块入口
[entry]
type = "module"
module = "com.velocitypowered.proxy"
mainClass = "com.velocitypowered.proxy.Velocity" # 可选
```

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `entry.type` | 字符串 | 是 | 入口类型：`"jar"`、`"class"` 或 `"module"` |
| `entry.path` | 字符串 | `jar` 时必填 | JAR 路径，相对 `process.workingDirectory` 解析 |
| `entry.mainClass` | 字符串 | `class` 时必填 | 主类名（`module` 模式下可选） |
| `entry.module` | 字符串 | `module` 时必填 | Java 模块名 |

若在 `[entry]` 中传入以 `@` 开头的参数，需在 `jvm.extraArguments` 中同时启用 `--disable-@files`。

---

## `[process]`

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `process.workingDirectory` | 字符串 | 否 | 相对节点根目录的工作目录，默认 `.`；`velocity.toml` 按此目录定位 |
| `process.environment` | 表（`string -> string`） | 否 | 合并到 Java 进程环境的环境变量覆盖 |

---

## `[jvm]`

结构化参数按表内顺序生成，之后原样追加 `jvm.extraArguments`：

| 键 | 类型 | 生成的参数 | 说明 |
| --- | --- | --- | --- |
| `jvm.initialHeap` | 字符串 | `-Xms<VALUE>` | 初始堆内存（如 `"512M"`） |
| `jvm.maximumHeap` | 字符串 | `-Xmx<VALUE>` | 最大堆内存（如 `"1G"`） |
| `jvm.maxDirectMemory` | 字符串 | `-XX:MaxDirectMemorySize=<VALUE>` | Netty 堆外数据包缓冲区上限 |
| `jvm.collector` | 字符串 | `-XX:+Use<GC>` | `serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon` |
| `jvm.alwaysPreTouch` | 布尔值 | `-XX:+AlwaysPreTouch` / `-XX:-AlwaysPreTouch` | 启动阶段预触碰堆内存页 |
| `jvm.extraArguments` | 字符串数组 | 原样追加 | 每个元素作为一个独立参数 |

---

## `[authlib-injector]`

可选的第三方 Yggdrasil 外置认证表，生成的 `-javaagent` 与 `-Dauthlibinjector.*` 参数追加在 `jvm.extraArguments` 之后。

| 键 | 类型 | 说明 |
| --- | --- | --- |
| `authlib-injector.apiUrl` | 字符串 | 启用该表时必填，认证服务器 API 地址 |
| `authlib-injector.jar` | 字符串 | 留空时托管至 `.mcpm/authlib-injector/authlib-injector.jar`；非空时使用自定义 JAR（相对节点根目录解析） |
| `authlib-injector.noLogFile` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.noLogFile` |
| `authlib-injector.mojangNamespace` | 字符串 | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.mojangProxy` | 字符串 | Mojang 命名空间特性使用的代理地址 |
| `authlib-injector.legacySkinPolyfill` | 字符串 | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.debug` | 字符串数组 | 逗号拼接调试选项（`verbose` / `authlib` / `dumpClass` / `printUntransformed`） |
| `authlib-injector.ignoredPackages` | 字符串数组 | 逗号拼接额外忽略的 Java 包前缀 |
| `authlib-injector.disableHttpd` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.disableHttpd` |
| `authlib-injector.httpdPort` | 整数 | 内置 HTTP 端口（`0`–`65535`，`0` 为随机端口） |
| `authlib-injector.noShowServerName` | 布尔值 | 为 `true` 时输出 `-Dauthlibinjector.noShowServerName` |
| `authlib-injector.mojangAntiFeatures` | 字符串 | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.profileKey` | 字符串 | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.usernameCheck` | 字符串 | `"default"` / `"enabled"` / `"disabled"` |

---

## `[proxy]`

单次启动生效的 Velocity 命令行选项：

| 键 | 类型 | 生成的参数 | 说明 |
| --- | --- | --- | --- |
| `proxy.port` | 整数（`1`–`65535`） | `--port <PORT>` | 本次启动覆盖 `velocity.toml` 中的 `bind` 端口 |
| `proxy.extraArguments` | 字符串数组 | 原样追加 | 附加 Velocity 启动参数，追加在 `--port` 之后 |

---

## `[cluster]` 与 `[cluster.servers]`

可选的同 Host 声明式集群拓扑配置。省略 `[cluster]` 时节点作为单实例 Velocity 运行。

### `[cluster]` 全局策略

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `cluster.portRange` | 字符串 | 无 | 逗号分隔的单端口与闭区间（如 `"30000,30010-30100"`），供 `port = "auto"` 分配 |
| `cluster.autoStart` | 布尔值 | `true` | `true` 自动拉起已停止受管子服，`false` 仅复用运行中子服 |
| `cluster.overrideAuth` | 布尔值 | `false` | 启动受管子服时是否传递父节点生效的 `authlib-injector.apiUrl` |
| `cluster.onStop` | 字符串 | `"owned"` | 父节点优雅停机时的子服回收策略：`"keep"` / `"owned"` / `"always"` |
| `cluster.host` | 字符串 | `"127.0.0.1"` | 受管子服写入 `velocity.toml` `[servers]` 时的默认连接主机 |
| `cluster.try` | 字符串数组 | 无 | 可选的 `[servers].try` 回退顺序（每项须存在于 `[cluster.servers]`） |

### `[cluster.servers]` 子服声明

以 Velocity 路由名为键，支持**受管工作区**与**外部端点**两种声明：

```toml
[cluster.servers]
# 1. 受 mcpm 管理的本机工作区（Minecraft 服务端或嵌套 Velocity 节点）
lobby = { path = "../lobby", port = "inherit" }
game  = { path = "../game", port = "auto", portRange = "30100-30200", onStop = "always", autoStart = true, overrideAuth = true, host = "127.0.0.1" }
mini  = { path = "../mini", port = 25570 }

# 2. 外部端点（仅写入 velocity.toml [servers]）
legacy = { address = "192.168.1.20:25565" }
```

#### 受管工作区字段

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `path` | 字符串 | 是 | 同一 Host 上的工作区路径（相对当前节点根目录解析） |
| `port` | 字符串 / 整数 | 是 | `"inherit"`（复用运行中或静态端口）、`"auto"`（从 `portRange` 分配空闲端口）或固定端口 `1`–`65535` |
| `autoStart` | 布尔值 | 否 | 覆盖 `cluster.autoStart` |
| `overrideAuth` | 布尔值 | 否 | 覆盖 `cluster.overrideAuth` |
| `onStop` | 字符串 | 否 | 覆盖 `cluster.onStop`（`"keep"` / `"owned"` / `"always"`） |
| `host` | 字符串 | 否 | 覆盖 `cluster.host` |
| `portRange` | 字符串 | 否 | 覆盖 `cluster.portRange`（`port = "auto"` 时生效） |

#### 外部端点字段

| 键 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `address` | 字符串 | 是 | 外部连接地址，格式为 `host:port` 或 `[ipv6]:port` |

### 集群行为规则

- **路由命名**：路由键名需非空、区分于保留名 `try` 与 `root`（大小写不敏感），且同层内按 ASCII 大小写不敏感唯一。
- **共享目标一致**：同一 `[cluster.servers]` 下多个路由指向同一规范工作区路径时，生效的 `port`、`overrideAuth`、`onStop` 及有效 `portRange` 需保持一致。
- **`overrideAuth` 传递**：
  - 启动受管子服时注入父节点生效的 `authlib-injector.apiUrl`（含命令行 `-A`），保留子服其余 `[authlib-injector]` 配置；已在运行的子服直接复用。
  - 单独执行 `launch @route` 且显式传入 `-A` 时，以显式值为准并给出提示。
  - 嵌套子 Velocity 节点继承父节点 `apiUrl`，并在自身开启 `overrideAuth` 时继续向下传递。
- **`onStop` 策略**（父节点优雅停机或取消待执行自动重启时触发）：
  - `"keep"`：保持子服继续运行。
  - `"owned"`：优雅停止由当前父节点本次运行拉起的子服。
  - `"always"`：优雅停止全部仍在运行的受管子服。
  - `kill`、进程异常崩溃与 `[[restart_on]]` 自动重启不影响子服运行。

---

## CLI 快捷参数与覆盖

`[java]`、`[jvm]`、`[authlib-injector]`、`[proxy]` 下的字段均可在 [`mcpm node launch`](launch.md#mcpm-node-launch) 时通过 `-O KEY=VALUE` 临时覆盖，或在 [`mcpm node init`](basics.md#mcpm-node-init) 时通过 `-c KEY=VALUE` 写入初始模板：

| CLI 选项 | 对应字段 | 说明 |
| --- | --- | --- |
| `-j`, `--java <EXECUTABLE>` | `java.executable` | 指定 Java 可执行文件 |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | `jvm.initialHeap` / `jvm.maximumHeap` | 设置最大堆（或同时设置初始堆与最大堆） |
| `-G`, `--gc <COLLECTOR>` | `jvm.collector` | 指定垃圾回收器 |
| `-E`, `--extra <ARGUMENT>` | `jvm.extraArguments` | 在 `-O` 之后原样追加一个 JVM 参数 |
| `-A`, `--auth <API_URL>` | `authlib-injector.apiUrl` | 指定认证 API 地址 |
| `-p`, `--port <PORT>` | `proxy.port` | 指定 Velocity `--port` 覆盖 |
| `-O`, `--override <KEY=VALUE>` | 任意托管字段 | 支持 `=`、`+=`、`+`、`:=` |

同一标量字段在单次调用中指定一次。

---

## 条件自动重启（`[[restart_on]]`）

省略全部 `[[restart_on]]` 块时关闭自动重启。配置后，Java 进程退出时自上而下依次匹配，首条匹配规则决定执行 `restart` 或 `stop`。

```toml
# 1. 固定延迟重启（simple）
[[restart_on]]
name = "simple-crash"
type = "simple"
exit_type = "crash"
exit_codes = [1]                      # 可选
max_runs = 3                          # 可选
window = "10m"                        # 可选
delay = "5s"                          # 默认 5s
action = "restart"                    # "restart"（默认）| "stop"

# 2. 指数退避重启（backoff）
[[restart_on]]
name = "crash-backoff"
type = "backoff"
exit_type = "crash"
initial_delay = "3s"
max_delay = "2m"
multiplier = 2.0
reset_after = "5m"
max_consecutive = 5
action = "restart"

# 3. 自定义 CEL 表达式（custom）
[[restart_on]]
name = "custom-rule"
type = "custom"
condition = 'exit.type == "crash" && exit.code != 137 && exits(["crash"], "10m") <= 3'
delay = "5s"
action = "restart"
```

### 通用字段

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `name` | 字符串 | `#1`、`#2`… | 规则唯一名称 |
| `type` | 字符串 | 必填 | 策略类型：`"simple"`、`"backoff"` 或 `"custom"` |
| `action` | 字符串 | `"restart"` | 命中后动作：`"restart"` 或 `"stop"` |

### `simple` 策略字段

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `exit_type` | 字符串 / 数组 | `"crash"` | 匹配的退出分类 |
| `exit_codes` | 整数数组 | 无 | 可选，仅匹配指定退出码 |
| `delay` | 时长字符串 | `"5s"` | 重启前等待时长 |
| `max_runs` | 整数 | 无 | 可选，时间窗口内允许的最大重启次数 |
| `window` | 时长字符串 | 无 | 可选，与 `max_runs` 配合使用的滑动时间窗口 |

### `backoff` 策略字段

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `exit_type` | 字符串 / 数组 | `"crash"` | 匹配的退出分类 |
| `exit_codes` | 整数数组 | 无 | 可选，仅匹配指定退出码 |
| `initial_delay` | 时长字符串 | `"5s"` | 首次崩溃后的初始等待时长 |
| `max_delay` | 时长字符串 | `"5m"` | 退避等待时长上限 |
| `multiplier` | 浮点数 | `2.0` | 连续崩溃等待倍增系数 |
| `reset_after` | 时长字符串 | `"10m"` | 稳定运行超过该时长后重置退避计数 |
| `max_consecutive` | 整数 | 无 | 可选，最大连续重启次数 |

### `custom` 策略字段

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `condition` | 字符串 | 必填 | CEL 布尔表达式，返回 `true` 时命中该规则 |
| `delay` | 时长字符串 | `"5s"` | 重启前等待时长 |

#### CEL 可用变量

`condition` 表达式可直接访问以下只读变量（全部为非空值）：

| 变量 | 类型 | 说明 |
| --- | --- | --- |
| `exit.type` | `string` | 退出分类：`"exit"`、`"crash"`、`"killed_by_kacco"` 或 `"killed_by_user"` |
| `exit.code` | `int` | Shell 风格退出码（信号终止时为 `128 + signal`） |
| `exit.signal` | `int` | 终止信号编号（非信号退出时为 `0`） |
| `exit.stop_requested` | `bool` | 退出前是否收到过优雅停机请求 |
| `run.uptime` | `duration` | 本次运行时长（CEL Duration，可与 `duration("60s")` 比较） |
| `run.uptime_secs` | `int` | 本次运行时长（秒） |
| `run.attempt` | `int` | 当前运行代次（首次启动退出为 `1`） |
| `run.total_restarts` | `int` | 本次托管会话累计自动重启次数 |
| `run.consecutive_crashes` | `int` | 连续崩溃次数 |
| `run.rcon_ever_connected` | `bool` | 本次运行是否连接过 RCON（Velocity 节点恒为 `false`） |
| `now` | `timestamp` | 退出时刻的本地带时区时间戳（支持 `now.getHours()` 等方法） |

`crash` 变量结构（面向 Minecraft 崩溃报告，Velocity 节点下均为以下空值）：

```ts
crash = {
  detected: false,
  count: 0,
  reports: [],
  parsed: false,
  type: "none",
  desc: "",
  path: "",
  error: "",
}
```

#### CEL 历史统计函数

| 函数签名 | 返回值 | 说明 |
| --- | --- | --- |
| `executed(rules, window)` | `int` | 统计 `window` 时间窗口内指定规则名列表的命中次数；`rules` 为 `[]` 匹配全部规则，`window` 为 `""` 表示全历史 |
| `exits(types, window)` | `int` | 统计 `window` 时间窗口内指定 `exit_type` 列表的退出次数；`types` 为 `[]` 匹配全部退出，`window` 为 `""` 表示全历史 |

常用 CEL 示例：

```cel
# 崩溃且本次稳定运行超过 30 秒，且 10 分钟内崩溃不超过 3 次时重启
exit.type == "crash" && run.uptime_secs >= 30 && exits(["crash"], "10m") <= 3

# 非优雅停机请求导致的任意异常退出，且本规则 1 小时内触发少于 5 次
!exit.stop_requested && exit.type == "crash" && executed(["custom-rule"], "1h") < 5
```

### Velocity 退出分类与 `exit_type`

| 退出结果 | `exit_type` 值 | 说明 |
| --- | --- | --- |
| 退出码 `0` | `"exit"` | 正常关停（`shutdown`、`end` 或 `mcpm node stop`） |
| 非零退出码或非 `SIGKILL` 信号 | `"crash"` | 异常终止或启动配置错误 |
| `mcpm node kill` / `@kill` | `"killed_by_kacco"` | 由 mcpm 主动强制终止（别名 `"killed_by_mcpm"`） |
| 外部 `SIGKILL`（信号 `9`） | `"killed_by_user"` | 被外部进程终止（如 `kill -9` 或 OOM Killer） |
| 任意退出 | `"any"` | 匹配以上全部退出分类 |

---

## 与原生 Velocity 文件的分工

- **单实例节点**：`velocity.toml` 与 `forwarding.secret` 由 Velocity 首次启动时原生生成。
- **集群节点**：执行 `launch` 与 `reload` 时，若 `velocity.toml` 尚不存在且 `[entry]` 为 `type = "jar"`，mcpm 从 JAR 提取默认模板并同步受管路由键与 `[servers].try`；`forwarding.secret` 仍由 Velocity 原生生成。
- **只读检查**：`node info` 读取 `<workingDirectory>/velocity.toml` 摘要并检查 `forwarding-secret-file` 的存在状态。
- **端口确定**：`status` 在未配置 `proxy.port` 与命令行 `--port` 时，以 `<workingDirectory>/velocity.toml` 的 `bind` 作为计划代理端口。
