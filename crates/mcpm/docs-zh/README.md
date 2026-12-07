# mcpm 命令文档

mcpm 用于管理 Minecraft 服务端、Velocity 代理节点、客户端、Mod 与缓存。

[English](../docs/README.md)

## 命令入口

| 可执行程序 | 范围 | 示例 |
| --- | --- | --- |
| `mcpm`、`mcpm-server` | 服务端命令、`node` 命令族及自动路由命令（`info`、`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`） | `mcpm status` / `mcpm node new ./proxy` |
| `mcpmc`、`mcpm-client` | 本机客户端命令族 | `mcpmc list` |
| `mcpm-tools` | 全量命令集合（`server`、`node`、`client`、`mods`、`cache`、`crash-report`、`customize`、`debug`） | `mcpm-tools node info ./proxy` |
| `kaccod` | 远端执行与连接复用守护程序 | 参见 [kaccod 文档](../../kaccod/docs-zh/README.md) |

## 文档导航

| 文档 | 内容 |
| --- | --- |
| [Server 命令族](server/README.md) | 服务端创建、登记、配置修改、日常运维、自动化控制与 Stash。 |
| [Node 命令族（Velocity）](node/README.md) | Velocity 代理节点创建、手动/远端登记、`node.toml` 配置、`[cluster]` 集群编排、实时拓扑图、`reload`、日常运维与顶层自动路由。 |
| [Mod 命令族](mods/README.md) | 独立 Mod 检查（`list`、`info`、`deps`、`digest`）、启停删除（`enable`、`disable`、`remove`）、依赖检查与依赖图（`check`、`dep-graph`）、缓存、备份与[远程 Mod 来源](mods/source.md)。 |
| [Legacy 命令参考](legacy/README.md) | 尚未迁入新文档体系的 `client`、`cache`、`customize` 等参考文档。 |
| [递归命令帮助：`debug all-help`](debug/all-help.md) | 导出当前可执行文件的完整命令树帮助。 |
| [kaccod](../../kaccod/docs-zh/README.md) | 远端服务（`serve`）与本机 SSH 复用连接（`link`）。 |
| [Backend 模块](../../kacco/docs-zh/README.md) | 后端操作定义与工作区规范（开发参考）。 |

> 运行 `mcpm-tools debug hello` 可快速查看服务端创建、迁移与启动速览。

## 通用选项

以下选项由服务端与 Tools 入口提供，可放在子命令之前或之后；各命令实际支持范围以其文档和 `--help` 为准。

| 选项 | 说明 |
| --- | --- |
| `--ssh <COMMAND>` | 指定 SSH 连接命令（如 `ssh -i key user@host`）。指定后，目标路径按远端主机解释。 |
| `--ssh-daemon <PATH>` | 指定远端 `kaccod` 路径；要求同时传入 `--ssh`。省略时优先读取远端安装记录，再回退到 `PATH`。 |
| `--log-level <LEVEL>` | 控制 stderr 诊断日志级别：`off`、`error`、`warn`、`info`、`debug`、`trace`。省略时读取 `MCPM_LOG_LEVEL`，未设置则默认为 `warn`。 |
| `--remote-logs` | 将远端日志转发至本机 stderr（受 `--log-level` 过滤；远端错误始终显示）。 |
| `--raw` | 强制使用 Raw 模式。 |
| `-h`, `--help` | 显示当前命令帮助。 |
| `-V`, `--version` | 显示简洁版本（`-V`）或详细构建信息（`--version`）。 |

补充说明：

- **SSH 要求**：使用密钥或 `ssh-agent` 非交互认证；首次连接需手动接受 host key。Windows 远端默认 Shell 要求为 `cmd`。连接失败不会回退到本机执行。
- **诊断日志**：stderr 日志在级别前标注来源 crate（如 `[kacco-lib] INFO …`）；完整模块路径同时写入本机日志文件。

## 输出模式

所有命令均支持 **Console** 与 **Raw**，需要交互选择的命令默认进入 **TUI**：

| 模式 | 触发方式 | 表现 |
| --- | --- | --- |
| **TUI** | 支持交互的命令在终端默认启用 | 本机交互界面；可通过 `--no-ui` 退出 TUI。 |
| **Console** | 终端 stdout 默认（或 `--no-ui`） | 带主题配色与排版的可读文本。 |
| **Raw** | 显式 `--raw`，或 stdout 被重定向/管道化 | 无交互、无颜色、无装饰；输出 TSV 或原始字节流，便于脚本消费。 |

- 进度条、警告、提示与诊断统一写入 **stderr**，不污染 stdout。
- 设置环境变量 `NO_COLOR` 会关闭颜色并保留 Console 排版；Raw 模式始终无样式。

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
