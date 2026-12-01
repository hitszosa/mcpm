# Server 命令族

入口：

| 入口 | 命令格式 |
| --- | --- |
| `mcpm` | `mcpm <命令>` |
| `mcpm-server` | `mcpm-server <命令>` |
| `mcpm-tools` | `mcpm-tools server <命令>` |

以下以 `mcpm` 展示。通用术语、全局选项和输出模式见 [README](../README.md)。

`mcpm --help` 按以下五类组织命令：

| 分类 | 页面 | 命令与内容 |
| --- | --- | --- |
| **Setup & Inspection**（创建与查看） | [创建服务端](new.md)、[基础](basics.md) | `new`、`init`、`info`；创建、登记、查看与升级服务端元数据。 |
| **Configuration**（配置修改） | [安装 Mod 加载器](add-loader.md) | `add-loader`；为已登记的原版服务端原地安装 Forge、Fabric 或 NeoForge。 |
| **Server Operations**（服务运维） | [启动与连接](launch.md)、[状态查询](status.md)、[日志查看](logs.md)、[执行命令](exec.md)、[停止、强杀与等待](control.md) | `launch`、`attach`、`status`、`logs`、`exec`、`stop`、`kill`、`wait`。 |
| **Mod Management**（Mod 管理） | [Stash](stash.md)、[Legacy](../legacy/README.md) | `mods`、`stash`（`create`、`switch`、`status`、`list`、`info`、`rename`、`delete`、`verify`）。 |
| **Other**（杂项） | [递归命令帮助](../debug/all-help.md)、[Legacy](../legacy/README.md) | `crash-report`、`debug`、`help`。 |

## 目标选择

| 目标传入方式 | 命令 |
| --- | --- |
| 直接通过主参数传入路径 | `new`、`info`、`init` |
| 通过 `-s` / `--server PATH` 指定 | `add-loader`、`launch`、`attach`、`logs`、`exec`、`stop`、`kill`、`wait`、`status` |
| 通过 `--server PATH` 指定 | `stash` |

省略目标路径时，默认使用当前目录 `.`。

`mods` 等尚未归入本目录的命令见 [旧文档](../legacy/README.md)。

## 输出

所有命令都支持 Console 和 Raw，字段与 Raw 列顺序见各命令页面。诊断和进度使用 stderr；大量记录前的确认直接读写终端。stdout 被重定向时使用 Raw。

`info`、`init`、`new` 和 `add-loader` 使用相同的服务端信息摘要，包含身份、RCON 状态及启动配置文件状态。摘要中的 RCON 密码脱敏；`new` 创建 RCON 后另行显示完整密码。
