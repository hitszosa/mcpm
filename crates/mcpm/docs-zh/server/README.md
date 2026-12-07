# Server 命令族

Server 命令族覆盖 Minecraft 服务端的创建、登记、加载器安装、交互与自动化运维以及 Mod 快照管理。通用术语、全局选项和输出模式见 [总览](../README.md)。

[English](../../docs/server/README.md)

## 命令入口

以下三种入口提供完全相同的服务端命令，本文档以 `mcpm` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm <命令>` |
| `mcpm-server` | `mcpm-server <命令>` |
| `mcpm-tools` | `mcpm-tools server <命令>` |

## 命令总览

命令按 `mcpm --help` 的五个分组组织：

### 创建与查看（Setup & Inspection）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `new` | 在新目录或空目录创建原版服务端（可选安装 Mod 加载器）或独立服务端核心（`paper`、`purpur`、`folia`、`leaves`）。 | [创建服务端](new.md) |
| `init` | 登记已有 Local 服务端（静态脚本识别或手动指定）或创建 Remote workspace。 | [基础：info、init](basics.md) |
| `info` | 查看 `.mcpm/server.json`（v5）身份、RCON 与启动配置摘要；`-u` 升级 v1–v4 旧版登记。 | [基础：info、init](basics.md) |

### 配置修改（Configuration）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `add-loader` | 为已登记的 v5 原版服务端原地安装 Forge、Fabric 或 NeoForge。 | [安装 Mod 加载器](add-loader.md) |

### 服务运维（Server Operations）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `launch` | 启动托管 Java 实例；默认进入交互界面，`-D` 后台运行，`-D -w` 等待就绪。 | [启动与连接](launch.md) |
| `attach` | 连接到已运行的实例，查看实时日志、状态并交互输入命令。 | [启动与连接](launch.md) |
| `status` | 只读查询托管运行状态、PID、端口监听、RCON 状态与在线监听器数量（Velocity 集群默认展示实时拓扑图）。 | [状态查询](status.md) |
| `reload` | 单层重载 Velocity 节点并对齐直接 `[cluster.servers]` 子服（仅限 Velocity 节点）。 | [Node 日常运维](../node/operations.md#mcpm-node-reload) |
| `logs` | 只读查看或 `-f` 跟随托管日志，支持已退出留存日志与游标增量读取。 | [日志查看](logs.md) |
| `exec` | 非交互执行 Minecraft 命令并输出 RCON 回执，默认要求服务端处于 `Done`。 | [执行命令](exec.md) |
| `stop` | 优雅停止服务端或取消待执行的自动重启，默认等待退出完成。 | [停止、强杀与等待](control.md) |
| `kill` | 立即强制终止 Java 进程或取消待执行的自动重启。 | [停止、强杀与等待](control.md) |
| `wait` | 事件驱动只读等待服务端到达 `done`、`rcon` 或 `exited`。 | [停止、强杀与等待](control.md) |

### Mod 管理（Mod Management）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `stash` | 保存、校验、查看与切换 `mods/` 完整快照（`create` / `switch` / `status` / `list` / `info` / `rename` / `delete` / `verify`）。 | [Stash](stash.md) |
| `mods` | 结合服务端身份检查、缓存、依赖分析，以及在远程平台搜索、下载与识别 Mod。 | [服务端 Mod 管理](mods.md)、[服务端 Mod 来源](mods-source.md) |

### 杂项（Other）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node` | 创建、登记、查看和运维 Velocity 代理节点（`mcpm node <命令>`）。 | [Node 命令族](../node/README.md) |
| `crash-report` | 解析 Minecraft 崩溃报告文件（`crash-report info <FILE>`）。 | `mcpm crash-report --help` |
| `debug` | 导出递归帮助、预览终端调色板、校验安装包与调试锁。 | [递归命令帮助](../debug/all-help.md) |
| `help` | 显示指定子命令的帮助信息。 | `mcpm --help` |

> **Velocity 节点自动路由**：顶层 10 个命令（`info`、`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`）可直接面向 Velocity 节点工作区运行并严格校验专属选项（其中 `reload`、`--no-cluster` 与 `--no-graph` 仅限 Velocity 节点）。`new`、`init`、`add-loader`、`mods` 与 `stash` 绝不自动路由；创建或登记 Velocity 节点请使用 [`mcpm node`](../node/README.md)。

## 常见使用流

### 交互式搭建与运行

```sh
mcpm new ./server -v 1.21.4 -l fabric -e
mcpm launch ./server
```

### 命令行自动化编排

```sh
mcpm launch ./server -D -w done
mcpm wait ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server online"
mcpm logs ./server -n 50
mcpm stop ./server -t 60s --kill-on-timeout
```

## 目标选择

所有服务端命令在省略目标路径时均默认使用当前目录 `.`。显式传入 `--ssh` 时，路径按远端主机解释；未传 `--ssh` 时，若目标目录为 Remote workspace，自动沿用已保存的远端连接。

| 目标传入方式 | 适用命令 |
| --- | --- |
| 位置参数 `[PATH]` | `new`、`init`、`info`、`launch`、`attach`、`status`、`reload`、`logs`、`stop`、`kill`、`wait` |
| `-s` / `--server <PATH>` | `add-loader`、`exec`、`mods`、`stash` |

### 集群子节点选择器（`@route[/subroute...]`）

在 Velocity 集群根节点目录（或指向该节点的 Remote workspace）内执行面向已登记工作区的命令（`info`、`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`、`add-loader`、`mods`、`stash`）时，可直接传入 `@` 开头的子节点路径（如 `@server1`、`@subnode1/server4`）：

- 沿途所有父级 Velocity 节点必须处于 `Running` 状态，否则拒绝操作。
- 使用 `mcpm launch @<route>` 启动子节点时，按直接父节点的 `[cluster]` 端口策略分配/校验端口（拒绝手动 `-p`/端口覆盖），写入 `LaunchOrigin::Cluster`，并在启动后自动执行单层父节点路由同步与 `velocity reload`。
- 任何以 `@` 开头的字面路径始终按集群子节点解析；如需指向名称以 `@` 开头的本地目录，请使用 `./@server` 形式。

## 共用输出约定

- 所有命令均支持 **Console** 和 **Raw**（`--raw` 或 stdout 重定向）；`launch` 与 `attach` 在终端默认启用 **Inline TUI**。
- 诊断、进度与提示写入 stderr，不占用 stdout 数据输出；大规模输出前的确认直接读写终端。
- `new`、`init`、`info` 与 `add-loader` 共用统一的服务端信息摘要（包含身份、RCON 状态与配置文件状态）。摘要中的 RCON 密码自动脱敏；`new` 在首次生成 RCON 配置后另行显示完整密码。
