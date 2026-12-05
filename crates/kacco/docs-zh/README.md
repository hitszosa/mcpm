# Backend 模块

Backend（`kacco`）定义工作区、服务端、Mod 与缓存的 operation 及数据 codec。operation 不决定执行位置；本机或远端由调用方的 `kacco_exec::service::Executor` 选择。

| 模块 | 内容 |
| --- | --- |
| [Server operations](server/README.md) | 服务端信息、初始化、Remote stub 准备与 Mod 快照 |
| [Workspace operations](workspace.md) | 本机 workspace 检查和 Remote 连接登记 |

元数据目录与清单命名由 `kacco::config::AppLayout` 统一控制（默认为 `.kacco/` 与 `kacco.json`；`mcpm` 等调用方在启动时配置自有命名空间，如 `.mcpm/` 与 `mcpm.json`）。

[mcpm 命令](../../mcpm/docs-zh/README.md) · [English](../docs/README.md)
