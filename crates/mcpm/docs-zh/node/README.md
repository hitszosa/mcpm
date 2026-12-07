# Node 命令族（Velocity）

`node` 命令族用于创建、登记、查看和运维 Velocity 代理节点，支持单实例部署与基于 `node.toml` `[cluster]` 的多级集群编排。通用术语、全局选项与输出模式见[总览](../README.md)。

[English](../../docs/node/README.md)

## 命令入口

以下三种入口提供完全相同的 `node` 子命令，本文档以 `mcpm node` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm node <命令>` |
| `mcpm-server` | `mcpm-server node <命令>` |
| `mcpm-tools` | `mcpm-tools node <命令>` |

全局选项（`--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs`）适用于所有 `node` 命令。

## 命令总览

### 创建与查看（Setup & Inspection）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node new` | 下载经 SHA-256 校验的 Velocity 构建并在新目录或空目录初始化 `.mcpm/node.json` 与 `node.toml`。 | [搭建与查看：new、init、info](setup.md#mcpm-node-new) |
| `node init` | 手动登记已有本机 Velocity 目录，或创建指向远端 Velocity 节点的 Remote workspace。 | [搭建与查看：new、init、info](setup.md#mcpm-node-init) |
| `node info` | 查看节点身份、`node.toml` 状态、`velocity.toml` 只读摘要、可选 `[cluster]` 配置摘要与可选启动命令。 | [搭建与查看：new、init、info](setup.md#mcpm-node-info) |

### 节点运维（Node Operations）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node launch` | 启动托管 Velocity 代理（配置 `[cluster]` 时递归编排子服，可传 `--no-cluster` 跳过）；默认进入交互控制台（TUI 下在日志与输入框间展示带框动态状态面板），`-D` 后台返回，`-D -w done` 等待就绪。 | [日常运维](operations.md#mcpm-node-launch) |
| `node attach` | 连接到运行中的 Velocity 代理，查看实时日志、状态并交互输入命令。 | [日常运维](operations.md#mcpm-node-attach) |
| `node status` | 只读查询生命周期状态、PID、代理端口监听、Java TCP 监听与 `[cluster]` 实时拓扑图（`-d`/`--dynamic` 开启内联动态监控，`--no-graph` 仅看根节点）。 | [日常运维](operations.md#mcpm-node-status) |
| `node reload` | 单层对齐直接 `[cluster.servers]` 子服、同步 `velocity.toml` 并在代理运行时发送 `velocity reload`（传 `--no-start` 不拉起新子服）。 | [日常运维](operations.md#mcpm-node-reload) |
| `node logs` | 只读查看或 `-f` 跟随节点日志，支持最近一次已退出运行的留存日志与游标续读。 | [日常运维](operations.md#mcpm-node-logs) |
| `node exec` | 通过 stdin 非交互执行 Velocity 控制台命令，默认要求节点已到达 `Done`。 | [日常运维](operations.md#mcpm-node-exec) |
| `node stop` | 发送 `shutdown` 优雅停止节点（并按 `onStop` 策略处理受管子服）或取消待执行的自动重启，默认等待退出完成。 | [日常运维](operations.md#mcpm-node-stop) |
| `node kill` | 立即强制终止 Java 进程或取消待执行的自动重启（不关停集群子服）。 | [日常运维](operations.md#mcpm-node-kill) |
| `node wait` | 事件驱动只读等待节点到达 `done` 或 `exited`。 | [日常运维](operations.md#mcpm-node-wait) |

### 配置参考

| 文档 | 内容 |
| --- | --- |
| [`node.toml` 配置参考](config.md) | 完整 `node.toml` 字段说明（含 `[cluster]` / `[cluster.servers]`）、CLI 快捷参数、自动重启规则，以及与原生 `velocity.toml` 的分工。 |

## 顶层自动路由

以下 10 个顶层 `mcpm` 命令可直接面向 Velocity 节点工作区运行，本机目录、`--ssh` 与 Remote workspace 均适用：

| 命令 | 目标为 Server 时的 `mcpm <cmd>` | 目标为 Node 时的 `mcpm <cmd>` | 显式 `mcpm node <cmd>` |
| --- | --- | --- | --- |
| `info` | 展示 Minecraft 服务端信息 | 自动路由为节点信息（传入 `-u`/`--upgrade` 报错） | 仅允许 Node 工作区 |
| `launch` | 启动 Minecraft 服务端（默认进入交互控制台；传入 `--no-cluster` 报错） | 自动路由为节点/集群启动（默认进入交互控制台并在 TUI 下内嵌带框动态状态面板；支持 `-A`/`--auth`、`--auth-jar-policy`、`--mirrors`、`--mirror-timeout`；传入 `--world`、`-c`/`--communication`、`-w rcon` 或 Server 专属 `-O` 键报错） | 仅允许 Node 工作区 |
| `attach` | 附加到 Minecraft 服务端 | 自动路由为节点附加（`@stop` 与 `Ctrl+C` 发送 `shutdown`） | 仅允许 Node 工作区 |
| `status` | 展示服务端状态（含 RCON/崩溃列；传入 `-d`/`--dynamic` 或 `--no-graph` 报错） | 自动路由为节点状态、集群拓扑图或 `-d`/`--dynamic` 动态监控 | 仅允许 Node 工作区 |
| `reload` | 拒绝报错（仅限 Velocity 节点） | 单层重载节点与直接集群子服 | 仅允许 Node 工作区 |
| `logs` | 查看/跟随服务端日志 | 自动路由为节点日志 | 仅允许 Node 工作区 |
| `exec` | 执行服务端命令（RCON 或 stdin） | 自动路由为节点 stdin 命令（传入 `-r`/`--require-rcon` 报错） | 仅允许 Node 工作区 |
| `stop` | 发送 `stop` | 自动路由为节点优雅停机（发送 `shutdown` 并按 `onStop` 处理子服） | 仅允许 Node 工作区 |
| `kill` | 强杀服务端或取消重启 | 自动路由为节点强杀或取消重启 | 仅允许 Node 工作区 |
| `wait` | 等待 `done`、`rcon` 或 `exited` | 自动路由为节点等待（传入 `-u rcon` 报错） | 仅允许 Node 工作区 |

不自动路由的命令：

- **`mcpm new` 与 `mcpm init`**：始终面向 Minecraft 服务端。创建或登记 Velocity 节点请使用 `mcpm node new` 与 `mcpm node init`。
- **`mcpm add-loader`、`mcpm mods`、`mcpm stash`**：仅适用于 Minecraft 服务端；指向 Velocity 节点时明确报错。

## 常见使用流

### 创建并交互运行

```sh
mcpm node new ./proxy
mcpm launch ./proxy
```

### 命令行自动化编排

```sh
mcpm node new ./proxy -y
mcpm launch ./proxy -D -w done
mcpm status ./proxy
mcpm exec -s ./proxy "velocity info"
mcpm logs ./proxy -n 50
mcpm stop ./proxy -t 60s --kill-on-timeout
```

### 声明式集群编排流

```sh
mcpm launch ./proxy -D -w done         # 编排拉起 [cluster.servers] 子服、同步 velocity.toml 并启动代理
mcpm status ./proxy                    # 展示根节点状态与集群实时拓扑树
mcpm reload ./proxy                    # 修改 node.toml 后单层对齐直接子服并热重载代理
mcpm stop ./proxy                      # 优雅停止 Velocity 并按 onStop 回收受管子服
```

## 目标选择与工作区布局

省略目标路径时，所有命令默认使用当前目录 `.`。显式传入 `--ssh` 时路径按远端主机解释；未传 `--ssh` 且目标为 Remote workspace 时，自动沿用已保存的远端连接。在集群节点目录内，可使用 `@route[/subroute...]` 按静态拓扑直接操作受管子服/子节点（不要求父级 Velocity 正在运行；访问名称以 `@` 开头的本地目录请使用 `./@name`）。

| 目标传入方式 | 适用命令 |
| --- | --- |
| 位置参数 `[PATH]` | `node new`、`node init`、`node info`、`node launch`、`node attach`、`node status`、`node reload`、`node logs`、`node stop`、`node kill`、`node wait` |
| `-s` / `--server <PATH>` | `node exec` |

### 三种工作区类型

每个 mcpm 工作区都在 `.mcpm/mcpm.json`（版本 2）中声明自身类型：

| `type` | 本机文件 | 用途 |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`、`launch.toml`、`conf.toml` | 本机 Minecraft 服务端 |
| `"node"` | `.mcpm/node.json`、`node.toml` | 本机 Velocity 节点 |
| `"remote"` | `.mcpm/remote.json` | 远端连接 stub（`ssh`、`ssh_daemon`、`path`），指向远端 Server 或 Node |

工作区规则：

- **Remote stub 不缓存远端类型**：`.mcpm/remote.json` 只保存 SSH 连接和远端目录路径；远端是 Server 还是 Node 始终由远端 Host 直接确定。
- **禁止跨类型转换**：`server`、`node`、`remote` 三类工作区之间不可原地转换，传入 `--force` 同样拒绝。
- **向后兼容**：现有版本 1 清单（`"local"` 与 `"remote"`）及不含 `.mcpm/mcpm.json` 的旧服务端目录仍可直接使用；若目录缺少 `.mcpm/mcpm.json` 但存在 `.mcpm/node.json`、`node.toml` 或 `.mcpm/remote.json`，会明确报错而非回退为服务端。

## 共用输出约定

- 所有命令均支持 **Console** 和 **Raw**（`--raw` 或 stdout 重定向）；`launch` 与 `attach` 在终端默认启用 **Inline TUI**。
- 进度、提示、警告与诊断统一写入 **stderr**，不污染 stdout。
- 设置 `NO_COLOR` 会关闭颜色并保留 Console 排版。
