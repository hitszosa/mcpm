# Node 命令族（Velocity）

`node` 命令族用于创建、登记、查看、配置和运维 Velocity 代理节点，支持单实例部署与基于 `node.toml` `[cluster]` 的多级集群编排。通用术语、全局选项与输出模式说明见 [总览](../README.md)。

[English](../../docs/node/README.md)

## 命令入口

以下三种入口提供相同的 `node` 子命令，本目录文档以 `mcpm node` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm node <命令>` |
| `mcpm-server` | `mcpm-server node <命令>` |
| `mcpm-tools` | `mcpm-tools node <命令>` |

全局选项（`--format` / `--tui` / `--console` / `--tsv` / `--json`、`--ssh`、`--ssh-daemon`、`--log-level`、`--remote-logs`）适用于全部 `node` 命令。

## 命令总览

### 创建、登记与信息

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node new` | 下载 Velocity 构建并初始化新节点工作区 | [创建节点](new.md) |
| `node init` | 登记已有本机 Velocity 目录，或创建远端工作区 | [登记与信息](basics.md) |
| `node info` | 查看节点身份、配置摘要与启动命令 | [登记与信息](basics.md#mcpm-node-info) |

### 配置管理

| 文档 | 内容 |
| --- | --- |
| [`node.toml` 配置参考](config.md) | `node.toml` 完整字段说明与集群策略参考 |
| [`mcpm node config`](config-cli.md) | 命令行查看、读写、合并、校验与查询配置文件 |

### 启动与连接

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node launch` | 前台交互启动或 `-D` 后台启动 Velocity 与集群 | [启动与连接](launch.md) |
| `node attach` | 连接到运行中的 Velocity 节点或集群 | [启动与连接](launch.md#mcpm-node-attach) |

### 观测与运维

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `node status` | 静态查询或 `-d` 动态监控节点与集群状态 | [状态监控](status.md) |
| `node reload` | 单层对齐直接集群子服、同步路由并重载代理 | [集群重载](reload.md) |
| `node logs` | 查看日志快照或 `-f` 实时跟随输出 | [日志查看](logs.md) |
| `node exec` | 通过 stdin 非交互执行单条或批量控制台命令 | [命令执行](exec.md) |
| `node stop` | 优雅停止节点（按 `onStop` 回收子服）或取消重启 | [停机、强杀与等待](control.md#mcpm-node-stop) |
| `node kill` | 立即强制终止进程或取消重启 | [停机、强杀与等待](control.md#mcpm-node-kill) |
| `node wait` | 等待节点到达 `done` 或 `exited` | [停机、强杀与等待](control.md#mcpm-node-wait) |

## 顶层自动路由

以下 11 个顶层 `mcpm` 命令按目标工作区类型自动路由，本机目录、`--ssh` 远端路径与 Remote 工作区均适用：

| 顶层命令 | 指向 Velocity 节点时的行为 | 显式节点入口 |
| --- | --- | --- |
| `mcpm info` | 展示节点信息 | `mcpm node info` |
| `mcpm config` | 管理 `node.toml` / `velocity.toml` | `mcpm node config` |
| `mcpm launch` | 启动节点或集群 | `mcpm node launch` |
| `mcpm attach` | 连接运行中的节点或集群 | `mcpm node attach` |
| `mcpm status` | 查询节点或集群状态 | `mcpm node status` |
| `mcpm reload` | 重载节点与直接集群子服 | `mcpm node reload` |
| `mcpm logs` | 查看或跟随节点日志 | `mcpm node logs` |
| `mcpm exec` | 通过 stdin 执行控制台命令 | `mcpm node exec` |
| `mcpm stop` | 发送 `shutdown` 优雅停机 | `mcpm node stop` |
| `mcpm kill` | 强制终止节点或取消重启 | `mcpm node kill` |
| `mcpm wait` | 等待 `done` 或 `exited` | `mcpm node wait` |

创建或登记 Velocity 节点使用 `mcpm node new` 与 `mcpm node init`；顶层 `mcpm new`、`mcpm init`、`mcpm add-loader`、`mcpm mods`、`mcpm stash` 面向 Minecraft 服务端。

## 常见使用流

### 创建并交互启动

```sh
mcpm node new ./proxy
mcpm node launch ./proxy
```

### 自动化脚本编排

```sh
mcpm node new ./proxy -y
mcpm node launch ./proxy -D -w done
mcpm node status ./proxy
mcpm node exec -s ./proxy "velocity info"
mcpm node logs ./proxy -n 50
mcpm node stop ./proxy -t 60s --kill-on-timeout
```

### 集群日常运维

```sh
mcpm node launch ./proxy -D -w done     # 拉起 [cluster.servers] 子服、同步路由并启动代理
mcpm node status ./proxy                # 查看根节点状态与集群实时拓扑
mcpm node status ./proxy -d             # 进入实时动态监控
mcpm node reload ./proxy                # 修改 node.toml 后对齐直接子服并热重载代理
mcpm node stop ./proxy                  # 优雅停止代理并按 onStop 回收受管子服
```

## 目标选择与工作区类型

### 目标路径

省略路径参数时默认操作当前目录 `.`。显式传入 `--ssh` 时路径按远端主机路径解释；未传 `--ssh` 且目标为 Remote 工作区时，自动复用已保存的 SSH 连接。

在配置了 `[cluster]` 的节点目录内，可使用 `@route[/subroute...]` 按拓扑路由直接指定受管子服或嵌套子节点（如 `mcpm status @lobby`、`mcpm logs @minigames/bed`）；若本地目录名以 `@` 开头，传入 `./@name`。

| 目标传入方式 | 适用命令 |
| --- | --- |
| 位置参数 `[PATH]` | `node new`、`node init`、`node info`、`node launch`、`node attach`、`node status`、`node reload`、`node logs`、`node stop`、`node kill`、`node wait` |
| `-s`, `--server <PATH>` | `node config`、`node exec` |

### 工作区类型

每个 mcpm 工作区在 `.mcpm/mcpm.json` 中记录自身类型：

| `type` | 本机文件 | 用途 |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`、`launch.toml`、`conf.toml` | 本机 Minecraft 服务端 |
| `"node"` | `.mcpm/node.json`、`node.toml` | 本机 Velocity 代理节点 |
| `"remote"` | `.mcpm/remote.json` | 远端连接存根，指向远端 Server 或 Node |
