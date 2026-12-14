# Server 命令族

Server 命令族用于创建、登记、配置和运维 Minecraft 服务端，涵盖原版服务端、Mod 加载器、独立插件服务端核心以及 Mod 快照与依赖管理。通用术语、全局选项与输出模式说明见 [总览](../README.md)。

[English](../../docs/server/README.md)

## 命令入口

以下三种入口提供相同的服务端命令，本目录文档以 `mcpm` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm <命令>` |
| `mcpm-server` | `mcpm-server <命令>` |
| `mcpm-tools` | `mcpm-tools server <命令>` |

全局选项（`--format` / `--tui` / `--console` / `--tsv` / `--json`、`--ssh`、`--ssh-daemon`、`--log-level`、`--remote-logs`）适用于全部服务端命令。

## 命令总览

### 创建与查看

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `new` | 创建原版服务端（可选安装 Mod 加载器）或独立插件服务端核心 | [创建服务端](new.md) |
| `init` | 登记已有本机服务端，或创建指向远端服务端的 Remote 工作区 | [登记与信息](basics.md#mcpm-init) |
| `info` | 查看服务端身份、RCON 与配置摘要，或通过 `-u` 升级旧版登记 | [登记与信息](basics.md#mcpm-info) |

### 配置修改

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `config` | 命令行查看、读写、合并补丁、校验与查询配置文件 | [命令行配置管理](config-cli.md) |
| `add-loader` | 为已登记的 v5 原版服务端原地安装 Forge、Fabric 或 NeoForge | [安装 Mod 加载器](add-loader.md) |

### 服务运维

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `launch` | 前台交互启动或 `-D` 后台启动服务端 | [启动与连接](launch.md) |
| `attach` | 连接到运行中的服务端，查看实时日志并交互输入命令 | [启动与连接](launch.md#mcpm-attach) |
| `status` | 只读查询托管运行状态、PID、端口监听、RCON 状态与监听器数量 | [状态查询](status.md) |
| `reload` | 单层重载 Velocity 节点并对齐直接 `[cluster.servers]` 子服 | [Node 集群重载](../node/reload.md#mcpm-node-reload) |
| `logs` | 查看日志快照或 `-f` 实时跟随托管日志 | [日志查看](logs.md) |
| `exec` | 非交互执行单条或批量 Minecraft 控制台命令 | [命令执行](exec.md) |
| `stop` | 优雅停止服务端或取消待执行的自动重启 | [停机、强杀与等待](control.md#mcpm-stop) |
| `kill` | 立即强制终止 Java 进程或取消待执行的自动重启 | [停机、强杀与等待](control.md#mcpm-kill) |
| `wait` | 事件驱动只读等待服务端到达 `done`、`rcon` 或 `exited` | [停机、强杀与等待](control.md#mcpm-wait) |

### Mod 管理

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `stash` | 保存、对比、校验与切换 `mods/` 完整快照 | [Mod 快照（Stash）](stash.md) |
| `mods` | 检查、缓存、依赖分析及在远程平台搜索、下载与识别 Mod | [服务端 Mod 管理](mods/README.md)、[服务端 Mod 来源](mods/source/README.md) |

### 杂项

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node` | 创建、登记、查看和运维 Velocity 代理节点 | [Node 命令族](../node/README.md) |
| `crash-report` | 解析 Minecraft 崩溃报告文件（`crash-report info <FILE>`） | `mcpm crash-report --help` |
| `debug` | 快速入门、终端调色板、递归帮助、并发锁与安装包校验 | [Debug 命令族](../debug/README.md) |
| `help` | 显示指定子命令的帮助信息 | `mcpm --help` |

## 顶层自动路由

以下 11 个顶层命令按目标工作区类型自动路由至 Minecraft 服务端或 Velocity 节点，本机目录、`--ssh` 远端路径与 Remote 工作区均适用：

| 顶层命令 | 指向 Minecraft 服务端 | 指向 Velocity 节点 |
| --- | --- | --- |
| `mcpm info` | 展示服务端信息（支持 `-u` 升级） | [Node 信息](../node/basics.md#mcpm-node-info) |
| `mcpm config` | 管理 `conf.toml` / `launch.toml` / `server.properties` | [Node 配置](../node/config-cli.md) |
| `mcpm launch` | 启动服务端 | [Node 启动](../node/launch.md#mcpm-node-launch) |
| `mcpm attach` | 连接运行中的服务端 | [Node 连接](../node/launch.md#mcpm-node-attach) |
| `mcpm status` | 查询服务端状态 | [Node 状态](../node/status.md#mcpm-node-status) |
| `mcpm reload` | 仅适用于 Velocity 节点 | [Node 集群重载](../node/reload.md#mcpm-node-reload) |
| `mcpm logs` | 查看或跟随服务端日志 | [Node 日志](../node/logs.md#mcpm-node-logs) |
| `mcpm exec` | 通过 RCON 或 stdin 执行命令 | [Node 命令执行](../node/exec.md#mcpm-node-exec) |
| `mcpm stop` | 发送 `stop` 优雅停服 | [Node 停机](../node/control.md#mcpm-node-stop) |
| `mcpm kill` | 强制终止服务端或取消重启 | [Node 强杀](../node/control.md#mcpm-node-kill) |
| `mcpm wait` | 等待 `done`、`rcon` 或 `exited` | [Node 等待](../node/control.md#mcpm-node-wait) |

`mcpm new`、`mcpm init`、`mcpm add-loader`、`mcpm mods` 与 `mcpm stash` 面向 Minecraft 服务端；创建或登记 Velocity 节点使用 [`mcpm node`](../node/README.md)。

## 常见使用流

### 创建并交互启动

```sh
mcpm new ./server -v 1.21.4 -l fabric -e
mcpm launch ./server
```

### 自动化脚本编排

```sh
mcpm launch ./server -D -w done
mcpm wait ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server online"
mcpm logs ./server -n 50
mcpm stop ./server -t 60s --kill-on-timeout
```

## 目标选择与工作区类型

### 目标路径

省略路径参数时默认操作当前目录 `.`。显式传入 `--ssh` 时路径按远端主机路径解释；未传 `--ssh` 且目标为 Remote 工作区时，自动复用已保存的 SSH 连接。

| 目标传入方式 | 适用命令 |
| --- | --- |
| 位置参数 `[PATH]` | `new`、`init`、`info`、`launch`、`attach`、`status`、`reload`、`logs`、`stop`、`kill`、`wait` |
| `-s`, `--server <PATH>` | `add-loader`、`config`、`exec`、`mods`、`stash` |

### 集群子节点选择器

在配置了 `[cluster]` 的 Velocity 节点目录（或指向该节点的 Remote 工作区）内，可使用 `@route[/subroute...]` 直接指定受管子服或嵌套子节点（例如 `mcpm status @lobby`、`mcpm exec -s @minigames/bed "list"`）：

- 沿途所有父级 Velocity 节点需处于 `Running` 状态。
- 使用 `mcpm launch @<route>` 启动子服时，沿用直接父节点的 `[cluster]` 端口与认证策略，并在启动后同步父节点路由。
- 若本地目录名以 `@` 开头，传入 `./@name`。

### 工作区类型

每个 mcpm 工作区在 `.mcpm/mcpm.json` 中记录自身类型：

| `type` | 本机文件 | 用途 |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`、`launch.toml`、`conf.toml` | 本机 Minecraft 服务端 |
| `"node"` | `.mcpm/node.json`、`node.toml` | 本机 Velocity 代理节点 |
| `"remote"` | `.mcpm/remote.json` | 远端连接存根，指向远端 Server 或 Node |
