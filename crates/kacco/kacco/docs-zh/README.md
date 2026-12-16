# Backend 模块

Backend（`kacco`）定义工作区、Minecraft 服务端、Velocity 节点、托管运行时、Mod 与缓存的 operation 及数据 codec。operation 不决定执行位置；本机或远端由调用方的 `kacco_exec::service::Executor` 选择。

| 模块 | 内容 |
| --- | --- |
| [工作区与自动路由](workspace.md) | 三态工作区模型（`Server`、`Node`、`Remote`）、`.mcpm/mcpm.json` v2、`.mcpm/remote.json` v1、Shallow `workspace.*` 操作及统一 Host `info` 自动路由 |
| [Server operations](server/README.md) | Minecraft 服务端信息、初始化、Remote stub 准备、创建、加载器安装与 Mod 快照 |
| [Node operations](node/README.md) | Velocity 节点创建（`node.new`）、登记（`node.init`、`node.init.prepare_remote`）、检查（`node.info`）、`node.toml` 与只读 `velocity.toml` |
| [托管 Shim 与运行时](shim.md) | 领域中立的 `kacco::shim`、`operations::shim::*`、`RuntimeProfile`、`CommandPayload`、`LaunchOverrides` 与 `kacco_lib::local::managed` 基础设施 |

元数据目录与清单命名由 `kacco_lib::config::AppLayout` 统一控制（默认为 `.kacco/` 与 `kacco.json`；`mcpm` 等调用方在启动时配置自有命名空间，如 `.mcpm/` 与 `mcpm.json`）。

[mcpm 命令](../../../mcpm/docs-zh/README.md) · [English](../docs/README.md)
