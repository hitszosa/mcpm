> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# `mcpmc launch`

准备并启动一个或多个已安装版本，不提供 `--all`。

```sh
mcpmc launch [VERSION ...] [--directory PATH] [OPTIONS]
mcpmc launch 1.18.1 --directory "$HOME/Downloads/.minecraft" --java /path/to/java
mcpmc launch "整合包 A" "整合包 B" --directory "$HOME/Downloads/.minecraft" --username Player
mcpmc launch --directory "$HOME/Downloads/.minecraft"
mcpmc launch 1.21.1 --max-memory 4096 --width 1280 --height 720
mcpmc launch 1.21.1 --jvm-arg=-XX:+UseG1GC --game-arg=--fullscreen
mcpmc launch 1.21.1 --game-output null
mcpmc launch 1.21.1 --json
```

版本 ID 是 `mcpmc list` 显示的目录名，按传入顺序去重。先逐个准备并创建进程，再等待所有进程退出；某个版本失败仍继续启动其余版本。子进程退出失败也会使命令最终返回失败。

未指定 ID 时，在交互式 `Console` 模式下（`stdin`/`stdout`/`stderr` 为终端且非 `TERM=dumb`）打开终端选择器：上下键选择一个版本、`Enter` 启动、`Esc` 或 `Ctrl-C` 取消（取消发生在准备和创建进程之前，返回 `0` 且 `stdout` 为 0 字节）。在非交互环境、`TERM=dumb` 或 `--json` 模式下禁用选择器，必须显式指定 `VERSION`（不支持 `--all`）。

`--directory` / `-d` 指定 Minecraft 根目录，默认使用当前路径中最后一个目录名恰好为 `.minecraft` 的目录，不存在则使用当前目录。在 `Console` 模式下自动识别根目录时在 `stderr` 提示用 `mcpmc launch --directory .` 强制使用当前目录；`JSON` 模式隐藏该提示。

默认以每个版本自己的目录作为游戏目录和工作目录，共享根目录下的 libraries/assets。`--game-directory` 自定义游戏目录；`--shared-game-directory` 改用 Minecraft 根目录，两者互斥。相对目录覆盖路径均相对于 Minecraft 根目录解析。

## Java 和身份

| 参数 | 行为 |
| --- | --- |
| `--java PATH` | Java 可执行文件，默认使用 PATH 中的 `java`，不自动搜索或安装运行时。 |
| `--java-version-check minimum\|exact\|skip` | 默认 minimum，准备时检查 manifest 声明的 Java 主版本。 |
| `--java-arch ARCH`、`--java-bits 32\|64` | 覆盖宿主平台默认值以匹配所选 JVM；已知架构自动推断位数，显式位数优先。 |
| `--username NAME` | 默认离线 `Player`。 |
| `--uuid UUID` | 覆盖离线 UUID，或传入在线账号 UUID。 |
| `--access-token TOKEN` | 使用已有在线身份，必须提供 UUID；也可从 `MCPM_ACCESS_TOKEN` 环境变量读取。 |
| `--user-type TYPE` | 覆盖离线 legacy / 在线 msa 默认值。 |
| `--xuid ID`、`--client-id ID` | 可选账号字段，需同时提供 token。 |

状态输出及帮助中的环境变量信息不打印 token。此命令不负责登录或刷新令牌。预先设置 `MCPM_ACCESS_TOKEN` 后可使用：

```sh
mcpmc launch 1.21.1 --username Player --uuid ACCOUNT_UUID
```

## 游戏和运行配置

| 参数 | 行为 |
| --- | --- |
| `--min-memory MIB`、`--max-memory MIB`、`--stack-size KIB` | 正数 JVM 内存配置，不隐式覆盖内存；最小堆不能大于最大堆。 |
| `--jvm-arg VALUE`、`--game-arg VALUE` | 可重复追加参数；含空格时加引号，带横线的 JVM 参数推荐 `--jvm-arg=-X...`。 |
| `--main-class CLASS` | 覆盖解析后的主类。 |
| `--working-directory PATH` | 仅覆盖进程工作目录，默认游戏目录。 |
| `--width N`、`--height N` | 正数窗口大小，两者必须同时传入。 |
| `--fullscreen`、`--demo` | 启用全屏或演示模式。 |
| `--server ADDRESS`、`--port PORT` | 旧式服务器连接参数；port 要求 server。 |
| `--quick-play-singleplayer WORLD`、`--quick-play-multiplayer ADDRESS`、`--quick-play-realms ID` | 三者互斥，并与旧式 server 互斥，要求版本声明对应参数。 |
| `--libraries-directory PATH`、`--assets-directory PATH`、`--client-jar PATH` | 覆盖已安装的资源位置。 |
| `--natives-directory PATH` | natives 目录，默认为 `versions/<version>/<version>-natives`，退出后保留。 |
| `--use-existing-natives` | 需指定 natives 目录，跳过解压。 |
| `--no-logging-config` | 不传入 manifest 的日志配置参数。 |
| `--verify none\|default\|strict\|shallow` | 可选启动前完整性检查；默认 none；strict 对四类资源全部 hash，shallow 全部 size。 |

现有完整性检查使用标准缓存/JAR 路径，因此非 none 的 `--verify` 不能与自定义 libraries/assets/JAR 路径组合。未启用完整检查时，仍要求启动所需的本地文件存在。不下载资源、不安装 Loader、不自动修复依赖。

## 进程输出和生命周期

| 参数 | 行为 |
| --- | --- |
| `--game-output inherit\|null` | `Console` 模式下默认 `inherit`，`JSON` 模式下默认 `null`；`null` 隐藏游戏 stdout/stderr。同时传入 `--json` 与 `--game-output inherit` 会以退出码 `2` 报错。游戏 stdin 固定为 `null`。 |
| `--clear-env` | 清空继承的子进程环境，再应用覆盖。 |
| `--env KEY=VALUE` | 可重复设置子进程环境变量。 |
| `--unset-env KEY` | 可重复移除变量，优先于设置。 |

Java 版本探测也使用配置后的环境。清空环境时需提供可用的 PATH 或绝对 Java 路径。在 `Console` 模式下，继承的游戏日志共享命令输出流；若只希望保留生命周期状态行可显式传入 `--game-output null`。在 `JSON` 模式下，`--game-output` 自动默认为 `null` 以保护 `stdout` 的 NDJSON 纯净，显式传入 `--json --game-output inherit` 会在目录扫描和选择器前立即报错（`stdout` 0 字节，`stderr` 单行 `{"error": ...}`，退出码 `2`）。解压后的 natives 保留在版本目录下的 `<version>-natives` 中，后续启动继续向该目录解压并覆盖同名文件。

## 输出模式

全局 `Output options`、优先级链与错误格式见 [README](../../README.md)。

- **支持模式**：仅 `console`、`json`（**不支持 `tsv`**，亦不支持 `tui`）。
- **默认模式**：终端（TTY）与重定向（非 TTY）均默认为 `console`（不受 `cli.toml` `[output] non_tty_format` 覆盖）。
- 显式请求 `--tsv` 或 `--tui`（或通过 `MCPM_FORMAT` 指定）会立即报错并以退出码 `2` 退出。
- **Console**：
  - **`Interactive`（TTY）**：实时刷出彩色生命周期状态行（`Preparing <version>`、`Started <version>  PID <pid>`、`Exited <version>  <status>`）；逐版本启动或等待失败输出到 `stderr`。`NO_COLOR` 关闭颜色。
  - **`Plain`（非 TTY 默认）**：无 ANSI 的单行状态流并即时刷新（`Preparing <version>`、`Started <version> pid=<N>`、`Exited <version> exit_code=<N>` 或 `Exited <version> signal=<S>`）。
- **JSON**（`--json`）：实时 **NDJSON** 事件流——每个生命周期事件立即向 `stdout` 刷出一行紧凑 JSON。每条事件包含固定 7 个顶层键（缺失字段为 `null`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `event` | `string` | `"preparing"`、`"started"`、`"exited"` 或 `"failed"`。 |
| `version` | `string` | 版本目录名。 |
| `pid` | `number \| null` | 子进程 PID（`started`、`exited` 及等待阶段 `failed` 有值，其余为 `null`）。 |
| `exit_code` | `number \| null` | `exited` 时的数字退出码（非信号终止时）。 |
| `signal` | `number \| null` | `exited` 时的 POSIX 终止信号编号（被信号终止时）。 |
| `success` | `boolean \| null` | `preparing`/`started` 为 `null`；`exited` 为布尔值；`failed` 为 `false`。 |
| `error` | `object \| null` | `failed` 时的完整结构化 `ErrorJson` 对象（`remote`、`message`、`causes`、`branches`、`tips`）；其余为 `null`。 |

```json
{"event":"preparing","version":"1.21.1","pid":null,"exit_code":null,"signal":null,"success":null,"error":null}
{"event":"started","version":"1.21.1","pid":48210,"exit_code":null,"signal":null,"success":null,"error":null}
{"event":"exited","version":"1.21.1","pid":48210,"exit_code":0,"signal":null,"success":true,"error":null}
```

### 退出码与 `stderr`

- `0`：全部已启动子进程正常退出（退出码 `0`），或交互选择器取消（`stdout` 为 0 字节）。
- **`N`（单版本非零退出）** / **`128 + S`（单版本被 POSIX 信号 `S` 终止）**：单个版本正常 `wait()` 返回非零退出码或信号终止时，直接透传该退出码（或 `128 + S`），不追加额外 `error:` 包装（`JSON` 模式下 `stderr` 为 0 字节）。
- `1`：单版本准备/启动/等待失败，或多版本存在任意失败或非零退出（`JSON` 模式在 `stdout` 输出 `failed` / `exited` 事件且 `stderr` 保持 0 字节；`Console` 模式将错误链写至 `stderr`），或前置/致命/输出 I/O 错误。即使 `stdout` 写入发生 `BrokenPipe` 等错误，命令仍会等待并回收全部已启动的子进程，避免游戏进程孤立泄漏。
- `2`：参数语法错误、互斥冲突、`--tsv`、`--tui` 或 `--json --game-output inherit`。

## 启动诊断日志

全局 `--log-level info` 显示计划构建、资源验证、Java 版本检查、native 解压阶段、进程创建、PID 和退出状态。`debug` 增加普通完成提示、每个 native 压缩包的解压、平台、路径、库选择及最终脱敏的可执行文件/参数列表；`trace` 增加每个 native 条目、排除项、大小和必需文件检查。默认级别为 `warn`。日志写入 `stderr`，游戏输出仍由 `--game-output` 决定。启动日志对 token 和常见凭据参数脱敏，不输出环境变量的值。

```sh
mcpmc launch 1.18.1 --no-logging-config --log-level debug
```
