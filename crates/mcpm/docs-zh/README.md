# mcpm 命令文档

mcpm 用于管理 Minecraft 服务端、Velocity 代理节点、客户端、Mod 与缓存。

[English](../docs/README.md)

## 命令入口

| 可执行程序 | 范围 | 示例 |
| --- | --- | --- |
| `mcpm`、`mcpm-server` | 服务端命令、`node` 命令族及自动路由命令（`info`、`config`、`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`） | `mcpm status` / `mcpm node new ./proxy` |
| `mcpmc`、`mcpm-client` | 本机客户端命令族 | `mcpmc list` |
| `mcpm-tools` | 全量命令集合（`server`、`node`、`client`、`mods`、`cache`、`crash-report`、`customize`、`debug`） | `mcpm-tools node info ./proxy` |
| `kaccod` | 远端执行与连接复用守护程序 | 参见 [kaccod 文档](../../kacco/kaccod/docs-zh/README.md) |

## 文档导航

| 文档 | 内容 |
| --- | --- |
| [Server 命令族](server/README.md) | 服务端创建、登记、配置修改、日常运维、自动化控制、[服务端 Mod](server/mods/README.md)与 Stash。 |
| [Node 命令族（Velocity）](node/README.md) | Velocity 代理节点创建、手动/远端登记、`node.toml` 配置、`[cluster]` 集群编排、实时拓扑、`reload`、日常运维与顶层自动路由。 |
| [Mod 命令族](mods/README.md) | 独立 Mod 检查（`list`、`info`、`deps`、`digest`）、启停删除（`enable`、`disable`、`remove`）、依赖检查与依赖图（`check`、`dep-graph`）、缓存、备份与[远程 Mod 来源](mods/source/README.md)。 |
| [Debug 命令族](debug/README.md) | 快速入门（`hello`）、终端调色板（`palette`）、递归命令帮助（`all-help`）、并发锁调试（`lock`）与安装包校验（`validate`）。 |
| [Legacy 命令参考](legacy/README.md) | 尚未迁入新文档体系的 `client`、`cache`、`customize` 等参考文档。 |
| [kaccod](../../kacco/kaccod/docs-zh/README.md) | 远端服务（`serve`）与本机 SSH 复用连接（`link`）。 |
| [Backend 模块](../../kacco/kacco/docs-zh/README.md) | 后端操作定义与工作区规范（开发参考）。 |

> 运行 `mcpm-tools debug hello` 可快速查看服务端创建、迁移与启动速览。

## 通用选项

以下全局选项由所有可执行入口继承（`--ssh`、`--ssh-daemon` 与 `--remote-logs` 仅由服务端与 Tools 入口提供），可放在子命令之前或之后；各命令实际支持范围以其文档和 `--help` 为准。

| 选项 | 说明 |
| --- | --- |
| `--format <FORMAT>` | 指定输出模式：`tui`、`console`、`tsv`、`json`（与下方四个快捷选项互斥）。 |
| `--tui` | `--format tui` 的快捷别名。 |
| `--console` | `--format console` 的快捷别名。 |
| `--tsv` | `--format tsv` 的快捷别名。 |
| `--json` | `--format json` 的快捷别名。 |
| `--ssh <COMMAND>` | 指定 SSH 连接命令（如 `ssh -i key user@host`）。指定后，目标路径按远端主机解释。 |
| `--ssh-daemon <PATH>` | 指定远端 `kaccod` 路径；要求同时传入 `--ssh`。省略时优先读取远端安装记录，再回退到 `PATH`。 |
| `--log-level <LEVEL>` | 控制 stderr 诊断日志级别：`off`、`error`、`warn`、`info`、`debug`、`trace`。省略时读取 `MCPM_LOG_LEVEL`，未设置则默认为 `warn`。 |
| `--remote-logs` | 将远端日志转发至本机 stderr（受 `--log-level` 过滤；远端错误始终显示）。 |
| `-h`, `--help` | 显示当前命令帮助。 |
| `-V`, `--version` | 显示简洁版本（`-V`）或详细构建信息（`--version`）。 |

补充说明：

- **SSH 要求**：使用密钥或 `ssh-agent` 非交互认证；首次连接需手动接受 host key。Windows 远端默认 Shell 要求为 `cmd`。连接失败不会回退到本机执行。
- **诊断日志**：stderr 日志在级别前标注来源组件（如 `[kacco-lib] INFO …`）；完整模块路径同时写入本机日志文件。在 `json` 模式下，除非显式传入 `--log-level`、`MCPM_LOG_LEVEL` 或 `--remote-logs`，否则默认不会向 stderr 输出诊断日志，以确保 stderr JSON 纯净。

## 输出模式

mcpm 提供 **TUI**、**Console**、**TSV**、**JSON** 四种输出模式，每条命令只开放与自身语义匹配的模式集合（详见各命令文档或 `--help`）：

| 模式 | 显式参数 | 适用场景与表现 |
| --- | --- | --- |
| **TUI** | `--tui` / `--format tui` | 终端交互界面，用于浏览、筛选或实时附加控制。 |
| **Console** | `--console` / `--format console` | 可读文本输出，按终端自动切换两种排版：终端下为 **Interactive**（主题配色、对齐摘要、视觉分隔），stdout 非终端或 `TERM=dumb` 时为 **Plain**（无 ANSI 颜色、无装饰边框与宽度截断，面向管道与自动化直接阅读）。 |
| **TSV** | `--tsv` / `--format tsv` | 面向二维表格型查询/列表/校验命令：单行单记录、制表符（`\t`）分隔，字段内的 `\`、`\t`、`\n`、`\r` 统一转义为字面 `\\`、`\t`、`\n`、`\r`；支持 `Output options` 下的 `-H`/`--headers`（0 行数据时仍输出表头）以及 `--columns <COLUMNS>` / `--column <COLUMN>` 按规范列序筛选输出列。 |
| **JSON** | `--json` / `--format json` | 直接输出业务 JSON Object、JSON Array 或逐行 NDJSON（无顶层 `status` 包装），键名统一为 `snake_case`，缺失可选字段保留为 `null`。所有命令均支持作为显式选项启用。 |

### 模式决策优先级

输出模式按以下优先级从高到低确定：

1. **CLI 显式参数**（统一归类在 `--help` 的 `Output options` 下）：`--format <FORMAT>`、`--tui`、`--console`、`--tsv`、`--json`（五者互斥，同时传入以退出码 `2` 报错）。
2. **环境变量**：`MCPM_FORMAT`（取值 `tui`、`console`、`tsv`、`json`，不区分大小写；非法值以退出码 `2` 报错）。
3. **非终端配置文件偏好**：`~/.mcpm/frontend/cli.toml` 中的 `[output] non_tty_format = "console" | "tsv" | "json"`。**仅当** stdout 被重定向/管道化且当前命令为支持 TSV 的表格类命令（非终端默认 `tsv`）且支持目标格式时生效；非终端默认 `console` 的命令（写操作/控制动作、实时流、嵌套元数据、单值或原文查询）不受该配置覆盖。
4. **按 stdout 是否为终端自动选择**：
   - stdout 为交互终端时使用命令的终端默认模式（支持 TUI 的命令默认进入 TUI；若 stderr 非终端或 `TERM=dumb`，自动降级为 Console）。
   - stdout 被重定向或管道化时使用命令的非终端默认模式：支持 TSV 的表格类命令默认 **`tsv`**，其余所有命令默认无色 **`console`**。全仓没有任何命令以 `json` 作为非终端默认输出，需要 JSON 时通过 `--json`、`--format json`、`MCPM_FORMAT=json` 或（表格类命令的）`non_tty_format = "json"` 显式启用。

硬性校验：

- 显式请求当前命令不支持的格式时立即报错并以退出码 `2` 退出。
- 在非交互终端或 `TERM=dumb` 环境下显式传入 `--tui`（或 `MCPM_FORMAT=tui`）会以退出码 `2` 报错，不会静默降级。

### 颜色、进度与交互行为

- **颜色**：`stdout` 仅在 Console 模式且 stdout 为交互终端（`TERM != dumb`）时着色；`stderr` 在非 JSON 模式且 stderr 为交互终端（`TERM != dumb`）时着色。设置环境变量 `NO_COLOR` 会关闭全部颜色输出。
- **进度指示**：进度条与 Spinner 写入 `stderr` 并在结束时清除。Console 模式与“未显式指定格式、因管道重定向自动进入 TSV”且 stderr 连接终端（`TERM != dumb`）时显示进度；显式 `--tsv`、任意 `json` 模式、TUI 模式、stderr 非终端或 `TERM=dumb` 时不输出进度。
- **交互提示**：确认提示（`Y/n`）仅在 Console 模式且 stdin、stdout、stderr 均为终端时启用（交互选择器同时要求 `TERM != dumb`）；机器模式或非交互管道下不会阻塞等待输入，需要 `--yes` 或显式参数。

## 退出码与错误格式

### 退出码

| 退出码 | 含义 | 常见触发条件 |
| --- | --- | --- |
| `0` | 成功 | 命令正常完成（包括幂等无变更操作）。 |
| `1` | 运行时 / 业务错误 | 目标不存在、配置校验不通过、实例状态不满足、I/O / 网络 / SSH / 远端错误、批量检查发现异常项。 |
| `2` | 用法 / 模式错误 | 参数语法错误、互斥参数冲突、命令不支持所选输出模式、非终端强开 `--tui`、非法 `MCPM_FORMAT`。 |
| `130` | 中断（`SIGINT`） | 用户按 `Ctrl+C` 中断持续运行或阻塞等待的操作。 |

> 透传子进程退出码的命令（如 `mcpmc launch`）按子进程实际退出码返回。

### 错误输出格式

- **TUI / Console / TSV 模式**：错误以 `error:`（或 `remote error:`）、逐级 `caused by:` / `and:` 与恢复建议 `Tip:` 输出到 `stderr`。
- **JSON 模式**：命令整体失败时 `stdout` 保持 0 字节，`stderr` 输出单行紧凑、无 ANSI 转义的结构化 JSON 对象：

```json
{"error":{"remote":false,"message":"failed to update conf.toml","causes":["invalid conf.toml","jvm.gc.g1.regionSize requires jvm.gc.collector = \"g1\""],"branches":[],"tips":["Set `jvm.gc.collector=g1` together with G1 options."]}}
```

- `error.remote`（`bool`）：错误是否源自远端主机。
- `error.message`（`string`）：顶层错误摘要。
- `error.causes`（`string[]`）：逐级原因链。
- `error.branches`（`object[]`）：聚合错误的嵌套子分支（递归使用同一错误对象结构）。
- `error.tips`（`string[]`）：剥离样式后的纯文本恢复建议。
- 批量校验与报告类命令在检测到失败项时，仍将完整报告写入 `stdout`（`json` 模式下 `stderr` 保持 0 字节），同时返回退出码 `1`。

## 执行模型

```mermaid
flowchart LR
    subgraph local_host["本机"]
        cmd["mcpm 命令"] --> exe["Executor"]
        exe -->|"Local / Shallow"| local["本机 Operation::run"]
        exe -->|"Remote Host"| link["kaccod link"]
        local --> localdata["本机登记 / 目标数据"]
    end
    subgraph remote_host["远端主机"]
        serve["kaccod serve"] --> remote["远端 Operation::run"]
        remote --> remotedata["远端目标数据"]
    end
    link -->|"复用 SSH 连接"| serve
```

### 核心组件

| 组件 | 职责 |
| --- | --- |
| **mcpm** | 参数解析、目标选择、交互与终端展示。 |
| **Operation** | 后端业务单元，分为 **Shallow**（仅本机登记数据）与 **Host**（目标主机实际目录与进程）。 |
| **Executor** | 按显式 `--ssh` 或本机工作区登记决定本机直调或委托远端 `kaccod`。 |
| **kaccod link / serve** | 本机按 SSH 目标复用单条连接，远端常驻承载多次调用。 |

### 适用范围

- **统一走 `Operation + Executor + kaccod`**：所有支持远端/Host 操作的命令，包括 `server` 与 `node` 全部命令、`mods`、`cache`、`crash-report` 与 `debug lock`。远端主机只需安装 `kaccod`。
- **纯本机命令**：`client`（`list`、`check`、`launch`）、`customize` 以及 `debug` 的其余本机工具（`hello`、`palette`、`all-help`、`validate`）仅在本机运行，不接受 `--ssh`。

## 常用术语

| 术语 | 含义 |
| --- | --- |
| **Host** | 实际存放目标文件或运行服务端/节点的机器（本机或 SSH 远端）。 |
| **服务端目录** | 存放 Minecraft 服务端文件的目录，经 `new` 或 `init` 登记后由 mcpm 管理。 |
| **Local Server** | 工作区类型为 `"server"` 的服务端目录（版本 1 `"local"` 及无 `.mcpm/mcpm.json` 的旧服务端目录亦按 Local Server 处理）。 |
| **Velocity 节点（Node）** | 工作区类型为 `"node"` 的代理目录，包含 `.mcpm/node.json` 与 `node.toml`，可通过 `mcpm node` 或顶层自动路由命令管理。 |
| **Remote workspace** | 本机轻量目录，仅在 `.mcpm/remote.json` 中记录 SSH 连接与远端路径；远端属于 Server 还是 Node 由远端 Host 现场解析。 |
| **登记** | 保存在 `.mcpm/mcpm.json`（v2：`"server"` / `"node"` / `"remote"`）、`.mcpm/remote.json` 与领域元数据（`.mcpm/server.json` 或 `.mcpm/node.json`）中的工作区信息。 |
| **Loader** | 服务端 Mod 加载器（`fabric`、`forge`、`neoforge`）或独立插件核心（`paper`、`purpur`、`folia`、`leaves`）；`vanilla` 表示原版。 |
| **kaccod / link** | 远端执行程序（`kaccod serve`）与本机 SSH 连接复用进程（`kaccod link`）。 |
