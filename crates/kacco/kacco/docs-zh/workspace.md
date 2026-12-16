# 工作区与自动路由

工作区是 `kacco::workspace` 管理的目录级登记单元，由互斥的三态枚举定义：

- `Kind::Server`：本机 Minecraft 服务端工作区（`.mcpm/server.json` + `launch.toml` + `conf.toml`）。
- `Kind::Node`：本机 Velocity 节点工作区（`.mcpm/node.json` + `node.toml`）。
- `Kind::Remote`：本机轻量连接 stub（`.mcpm/remote.json`），指向 SSH 远端主机上的目标目录。

Host 上可执行的工作区构成子集 `HostDomain::{Server, Node}`。`Remote` 工作区本质上是纯连接指针，与命令行显式传入 `--ssh <COMMAND>` 加远端路径完全等价：本机绝不缓存远端目录是 `Server` 还是 `Node`，领域类型始终在目标 Host 上唯一解析。

## 操作

| Operation | 分类 | 输入 | 输出 |
| --- | --- | --- | --- |
| `workspace.inspect` | Shallow | `InspectInput { path }` | `WorkspaceInfo { kind, connection, remote_path }` |
| `workspace.register_remote` | Shallow | `RegisterRemoteInput { path, connection, remote_path, force }` | `()` |
| `info` | Host | `WorkspaceInfoInput { path, expected_domain, full_command, allow_legacy, upgrade_requested }` | `WorkspaceInfoOutput::{Server(ServerInfo), Node(NodeInfo)}` |

## 磁盘格式与向后兼容

以下路径名均遵循 `AppLayout`（`<meta_dir>` 默认为 `.kacco/`，`<app>.json` 默认为 `kacco.json`；`mcpm` 使用 `.mcpm/` 与 `mcpm.json`）。

### 1. 工作区清单：`<meta_dir>/<app>.json`（v2）

```json
{
  "version": 2,
  "type": "node"
}
```

- **版本 2（当前所有写入流程输出）**：严格校验 `type` 为 `"server"`、`"node"` 或 `"remote"`，且 `deny_unknown_fields`。
- **版本 1（向后兼容读取）**：`"local"` 归一化为 `Kind::Server`；`"remote"` 归一化为 `Kind::Remote`（此时 `Remote::load` 兼容回退读取旧版 v3 `<meta_dir>/server.json`）。
- **缺失清单文件**：
  - 若存在 `<meta_dir>/node.json`、`node.toml` 或 `<meta_dir>/remote.json`，按清单缺失快速失败返回 `WorkspaceError::MissingManifest`，绝不静默回退为旧版 `Server`。
  - 初始化例外：`require_init_kind(root, Kind::Node)` 允许仅含用户手写 `node.toml`（尚无任何工作区元数据）的全新目录初始化为 `Kind::Node`。
  - 其余情况按旧版 `Kind::Server` 兼容处理。

`AppLayout::is_reserved_server_root_entry` 同步保护 `<meta_dir>`、`<app>.json`、`conf.toml`、`launch.toml` 与 `node.toml`。

### 2. 远端连接指针：`<meta_dir>/remote.json`（v1）

```json
{
  "version": 1,
  "ssh": "ssh -i key user@host",
  "ssh_daemon": null,
  "path": "/srv/velocity-proxy"
}
```

- 由 `kacco::workspace::Remote` 独占编解码。
- 兼容读取旧字段别名 `ssh_mcpmd`（映射至 `ssh_daemon`）。
- 绝不存储或缓存远端的 `Server` / `Node` 领域信息。

## 工作区门禁与跨类型保护

`kacco::workspace` 在目标 Host 上强制校验领域边界：

| 接口 | 行为 |
| --- | --- |
| `resolve_host_domain(root, expected)` | 解析 `HostDomain::{Server, Node}`；遇到 `Kind::Remote` 报错 `WorkspaceError::RemoteTargetNotLocal`（禁止级联 Remote stub）；当 `expected` 为 `Some` 且与实际不符时报错 `WorkspaceError::DomainMismatch`。 |
| `require_host_domain` / `require_server` / `require_node` | 基于 `resolve_host_domain` 的单领域严格门禁。 |
| `require_init_kind(root, requested)` | `server.init`、`node.init` 与 `workspace.register_remote` 使用的初始化门禁；禁止 `Server`、`Node`、`Remote` 之间原地转换（`WorkspaceError::CrossTypeConversion`），即使 `force = true` 亦拒绝。 |
| `require_current_for_domain(root, domain)` | 校验当前版本元数据（`Server` 为 `server.json` v5，`Node` 为 `node.json` v1）。 |
| `Writer` | 统一通过 `<meta_dir>/server.lock`（`WorkspaceLock`）串行化跨进程登记写入、补齐 `<meta_dir>/.gitignore`，并提供 `mark_server()`、`mark_node()` 与 `remote()`。 |

## `workspace.inspect`

读取本机工作区登记并返回 `WorkspaceInfo { kind, connection, remote_path }`：

| 情况 | 结果 |
| --- | --- |
| `Kind::Server` 或 `Kind::Node` | 返回对应 `kind`，`connection` 与 `remote_path` 均为 `None` |
| `Kind::Remote` | 读取 `<meta_dir>/remote.json` v1（清单为 v1 时兼容读取旧版 v3 `<meta_dir>/server.json`），返回连接和远端路径 |
| 缺失清单但存在 `node.json`、`node.toml` 或 `remote.json` | 返回 `WorkspaceError::MissingManifest` |
| 清单损坏、不可读或版本不支持 | 返回错误 |

只读取本机登记，不启动 SSH，也不读取远端元数据。

### 目标选择（`workspace::resolve`）

| 情况 | 目标 |
| --- | --- |
| 显式 `--ssh` | 指定远端主机；`path` 按该主机解释 |
| 无显式 `--ssh`；路径为 `Remote` 工作区 | 登记中保存的远端 `connection` 与 `remote_path` |
| 无显式 `--ssh`；路径为 `Server`、`Node` 或未登记目录 | 本机 |
| 未提供路径 | 显式 `--ssh` 或本机；不检查工作区 |

显式 `--ssh` 始终优先于已保存的登记。连接或登记失败不会回退到本机执行。

## `workspace.register_remote`

将目标规范化为已存在的本机目录，通过 `Writer` 获取 `<meta_dir>/server.lock`，校验 `require_init_kind(root, Kind::Remote)` 后写入：

| 文件 | 内容 |
| --- | --- |
| `<meta_dir>/remote.json` | version 1：`ssh`、`ssh_daemon`、`path` |
| `<meta_dir>/<app>.json` | version 2：`type: "remote"` |
| `<meta_dir>/.gitignore` | 工作区忽略规则 |

- `force` 允许替换已有 `Remote` 连接（从旧版 v1 Remote 强制覆盖时，会在写入 v2 清单与 `remote.json` 后移除废弃的 v3 `<meta_dir>/server.json`）。
- `force` 不能将已有 `Server` 或 `Node` 工作区转换为 `Remote`，也不能覆盖位于元数据路径上的目录。
- 并发修改登记立即以 busy 报错。
- 两个 JSON 文件各自原子落盘；首次发布清单失败时会清理新写入的 `remote.json`。

### Remote stub 创建流程

- **Minecraft 服务端 stub**：
  1. Host `server.init.prepare_remote` 校验远端 Local Server 并完成 Git 准备。
  2. Shallow `workspace.register_remote` 在本机写入 `remote.json` v1 与清单 v2（`"remote"`）。
- **Velocity 节点 stub**：
  1. Host `node.init.prepare_remote` 校验远端 Local Node 并完成 Git 准备。
  2. Shallow `workspace.register_remote` 在本机写入 `remote.json` v1 与清单 v2（`"remote"`）。

本机 stub 不执行 Git 操作，也不重新发布远端配置。第 2 步失败不会回滚第 1 步已经完成的 Git 准备。

## 统一 Host `info`（`operations::info::Info`）

`info` 在目标 Host 单次调用内完成领域解析，使顶层 `mcpm info` 在本机、`--ssh` 与 Remote stub 下均零额外探测往返实现自动路由：

- 调用 `workspace::resolve_host_domain(&input.path, input.expected_domain)`。
- 命中 `HostDomain::Server`：委托 `server::info::inspect_server_info`，返回 `WorkspaceInfoOutput::Server(ServerInfo)`。
- 命中 `HostDomain::Node`：
  - 若 `upgrade_requested == true`，明确报错拒绝（`--upgrade` 仅适用于旧版 Minecraft 服务端工作区）。
  - 忽略 `allow_legacy`，委托 `node::info::inspect_node_info`，返回 `WorkspaceInfoOutput::Node(NodeInfo)`。
- 两个领域共享传输安全的 `StartCommand { directory, executable, arguments, windows }` 结构。

[Backend 模块](README.md) · [English](../docs/workspace.md)
