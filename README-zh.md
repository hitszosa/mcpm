<div align="center">

# mcpm

### mc package manager — 命令行 / TUI Minecraft 服务器、Velocity 群组与 Mod 管理工具

[![CI](https://img.shields.io/github/actions/workflow/status/hitszosa/mcpm/build.yml?branch=main&label=CI&style=flat-square)](https://github.com/hitszosa/mcpm/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/hitszosa/mcpm?include_prereleases&sort=semver&label=release&color=2563EB&style=flat-square)](https://github.com/hitszosa/mcpm/releases)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-10B981?style=flat-square)](#安装)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-EA580C?style=flat-square)](./Cargo.toml)
[![License: GPL-3.0](https://img.shields.io/github/license/hitszosa/mcpm?style=flat-square)](./LICENSE)

[English](./README.md) · [核心亮点](#核心亮点) · [功能进度](#功能进度) · [安装](#安装) · [命令手册](./crates/mcpm/docs-zh/README.md) · [Backend 文档](./crates/kacco/kacco/docs-zh/README.md)

</div>

---

**mcpm** 是一个面向本机与 SSH 远端主机的命令行 / TUI 工具，用于一站式创建、配置、守护和编排 Minecraft 服务端、Velocity 群组与 Mod。

> [!NOTE]
> 该项目仍在早期开发中，部分命令与配置格式可能随版本调整。

## 核心亮点

### 1. 自动从镜像源下载并安装服务器

- 支持Mod 加载器（`Forge` / `NeoForge` / `Fabric`）、插件端核心（`Paper` / `Purpur` / `Folia` / `Leaves`）或 `Velocity` 代理节点。
- 支持自定义下载源顺序。

```sh
mcpm new ./neoforge --version 1.20.1 --loader neoforge   # 创建 NeoForge 服务端
mcpm new ./paper --loader paper --eula                   # 创建 Paper 服务端
mcpm node new ./proxy                                    # 创建 Velocity 代理节点
```

![自动从镜像源下载并安装 NeoForge 服务端](./docs/assets/mirror-install.png)

### 2. Inline TUI 管理界面与动态命令提示

- Minecraft Server 动态命令提示自动解析 /help 获取，基于RCON接口执行。

- Velocity 内置命令提示。

![Inline TUI 控制台与动态命令提示](./docs/assets/tui-console-hints.jpg)

### 3. 随时 attach / detach，无需管理 tmux，支持多 Listener

每个托管服务端 / 代理节点均由独立的守护进程（shim）在后台常驻，彻底脱离当前终端生命周期，不再需要维护 tmux / screen 会话：

- **自由挂载与脱离**：使用 `-D` 后台启动，或在控制台中通过 `@detach` / `Ctrl+D` 随时脱离；随时 `mcpm attach` 即可重新接管。
- **多 Listener 实时协作**：允许多个终端同时 `attach` 到同一运行中的实例，任一终端发出的命令与输出都会实时同步给所有观察者，并清晰标注来自其他 Listener 的执行记录。

```sh
mcpm launch ./server -D -w done   # 后台启动并等待服务器就绪
mcpm attach ./server              # 随时挂载进入控制台（@detach / Ctrl+D 脱离）
mcpm --ssh 'ssh user@host' attach /srv/mc   # 远端服务器同样随时挂载
```

### 4. Velocity 群组编排与可视化实时状态面板

![Velocity 集群管理与可视化实时状态面板](./docs/assets/velocity-cluster-panel.jpg)

### 5. 面向脚本与 AI Agent 自动化调用的命令体系

所有命令均原生支持 **TUI / Console / Raw** 三种输出模式，前两种便于人类阅读，第三种便于自动化查询。

配合事件驱动等待（`launch -D -w`、`wait`）、非交互执行（`exec`）、带游标续读的日志查询（`logs`）、结构化状态查询（`status`）等命令，非常适合 CI 脚本和 AI Agent 直接编排运维：

```sh
mcpm launch ./server -D -w done          # 后台拉起并阻塞直到 Done
mcpm status ./server --raw -H            # 输出带表头的 TSV 状态供脚本 / Agent 解析
mcpm exec -s ./server "list"             # 通过 RCON / stdin 非交互执行命令
mcpm logs ./server -n 50 --raw           # 读取原始日志（支持游标增量续读）
mcpm stop ./server -t 60s --kill-on-timeout
```

<details>
<summary>查看常用命令总览（<code>mcpm --help</code>）</summary>

```text
Usage: mcpm [OPTIONS] <COMMAND>

Setup & Inspection:
  new           Create a vanilla, modded, or plugin-core server in a new or empty directory (Console, Raw)
  init          Register a Local Server or a Remote workspace
  info          Show server or Velocity node metadata and configuration (Console, Raw)

Configuration:
  add-loader    Install a mod loader onto a registered Vanilla server in place (Console, Raw)

Server & Node Operations:
  launch        Launch a Minecraft server or Velocity node and attach by default (TUI, Console, Raw)
  attach        Attach to an existing managed Minecraft server or Velocity node (TUI, Console, Raw)
  status        Show current server or Velocity node status and cluster topology; supports dynamic watch on Velocity (TUI, Console, Raw)
  reload        Reload a Velocity node and reconcile its direct cluster children (Console, Raw)
  logs          Inspect or follow managed server or Velocity node logs without sending commands (Console, Raw)
  exec          Execute console commands on a running Minecraft server or Velocity node (Console, Raw)
  stop          Gracefully stop a running server or Velocity node, or cancel a pending auto-restart (Console, Raw)
  kill          Force-kill a managed server or Velocity node, or cancel a pending auto-restart (Console, Raw)
  wait          Wait until a managed server or Velocity node reaches a target state (Console, Raw)

Proxy Nodes:
  node          Create, inspect, and manage Velocity proxy nodes

Mod Management:
  mods          Inspect, install, and manage mods for a registered server
  stash         Save, inspect and switch complete Mod snapshots (Console, Raw)

Other:
  crash-report  Inspect Minecraft crash report files (Console, Raw)
  debug         Inspect command help and terminal presentation
  help          Print this message or the help of the given subcommand(s)

Mode options:
      --raw  Disable TUI interaction, formatting, colors, progress, and hints

Global options:
      --log-level <LOG_LEVEL>  Diagnostic log level on stderr
      --ssh <COMMAND>          SSH connection command, e.g. "ssh -i key -p 2222 user@host"
      --ssh-daemon <PATH>      Remote kaccod daemon executable path; requires --ssh
      --remote-logs            Show remote logs on stderr, filtered by --log-level
```

</details>

### 还有更多丰富功能～

- **一键托管 `authlib-injector`**：Minecraft 服务端与 Velocity 节点均支持自动下载、SHA 校验与版本策略管理（`--auth-jar-policy`），并自动检测重复 `-javaagent`。

- **结构化配置与启动临时覆盖**：使用 `conf.toml` / `launch.toml` / `node.toml` 配置文件声明 JVM、垃圾回收器与启动参数，自动拼接参数；启动时支持 `-m` / `-G` / `-p` / `-A` / `-O` 等开关临时改写参数，便于调试。

- **条件自动重启与崩溃分析**：支持 `simple`、`backoff` 指数退避策略与 `CEL` 表达式自动重启规则；支持特判 Watchdog 等崩溃情况并运用不同重启策略。

- **Mod 检查、依赖图与快照管理**：快速浏览 Mod 信息、构建依赖图与静态冲突检查；在 CurseForge / Modrinth 上搜索下载与按文件倒查项目；通过 `stash` 一键备份与切换整套 Mods。

- **SSH 连接复用与 Remote workspace**：基于 `kaccod` 复用单条 SSH 连接，可以直接在本地复用 SSH 隧道操作远端服务器。

更多用法与完整选项说明请查阅 [命令手册](./crates/mcpm/docs-zh/README.md)，或在终端运行 `mcpm --help`。

---


## 功能进度

- ✅ Minecraft Server 的基本运维管理
  - ✅ 支持状态监测和生命周期管理的守护进程
  - ✅ 高度可配置化的条件自动重启策略（`simple` / `backoff` / `CEL`）
  - ✅ 可随时 attach / detach、支持多 Listener 的交互式控制台与动态命令提示
  - ✅ 基于 RCON 与 stdin 的命令执行
  - ✅ 一次性临时参数覆盖
  - ✅ 基于 `kaccod` 的 SSH 连接复用与远端运维（Remote workspace）
- ✅ Velocity 代理与群组服管理
  - ✅ 一键创建、登记与运维 Velocity 节点（`node.toml` 与顶层命令自动路由）
  - ✅ 声明式 `[cluster]` 群组编排（自动端口池、无损同步 `velocity.toml`、级联启停与 `reload`）
  - ✅ 集群实时拓扑与动态状态面板，支持交互控制台多子服快捷切换与 `@route` 直接操作
- ✅ Minecraft Server 的快速创建与配置
  - ✅ 使用结构化配置文件（`conf.toml` & `launch.toml`）配置启动与 JVM 参数
  - ✅ 一键配置与自动托管 [authlib-injector](https://github.com/yushijinhun/authlib-injector)（支持 Minecraft Server 与 Velocity 节点）
  - ✅ 一键创建指定版本的原版服务端、Mod 加载器（Forge / NeoForge / Fabric）及插件端核心（Paper / Purpur / Folia / Leaves）
  - ✅ 在已有原版服务器上一键安装 Mod 加载器
- ⬜ Mods 与插件管理
  - ✅ 快速浏览服务器或任意目录内的 mods 信息
  - ✅ 依赖分析、构建 mods 依赖图与静态冲突检查
  - ✅ 在 CurseForge / Modrinth 上搜索、下载及根据本地 mods 倒查项目
    - ⬜ 从 CurseForge / Modrinth 自动批量更新 mods 并检查冲突
  - ✅ mods 目录版本管理、备份与替换（`stash`）
  - ⬜ mods 自动解析依赖并安装
  - ⬜ 插件管理（Paper / Velocity 等插件生态的解析、依赖分析与管理）
  - ⬜ 一键安装 CurseForge / Modrinth 整合包提供的 server pack
  - ⬜ 在服务端 / 客户端之间自动同步 mods，并自动配置整合包更新 Web 服务

---

## 安装

安装测试版本 [v0.3.0](https://github.com/hitszosa/mcpm/releases/tag/v0.3.0)（测试版不再使用 `0.1.0-rcX` / `0.1.0-dev.xxx` 格式，直接使用 `0.x.y`）。
安装脚本仅支持 **v0.1.0-rc1 及更新版本**，不支持 `v0.1.0-rc1` 之前的版本（旧版本会在下载前被拒绝）。
六个程序及随包产物整套安装：`mcpm`、`mcpm-server`、`mcpmc`、`mcpm-client`、`mcpm-tools`、`kaccod`。

| 系统 | 架构 | 程序目录 | PATH 入口 |
| --- | --- | --- | --- |
| Windows | x64 | `%LOCALAPPDATA%\Programs\mcpm\bin` | 加入用户 PATH 和当前 PowerShell 会话 |
| macOS | Intel、Apple Silicon | `~/.local/share/mcpm/bin` | 在 `~/.local/bin` 创建链接 |
| Linux | x86_64、ARM64 | `~/.local/share/mcpm/bin` | 在 `~/.local/bin` 创建链接，使用静态链接的 musl 程序 |

默认安装不需要管理员权限。配置、缓存和日志继续保存在 `~/.mcpm`；项目目录中的 `.mcpm` 与程序安装独立。

### Windows（PowerShell 5.1 或更高版本）

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.ps1))) -Version v0.3.0
```

卸载：

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.ps1))) -Uninstall
```

PATH 对当前 PowerShell 和之后新开的终端生效，其他已打开的终端需要重新打开。升级时如提示文件被占用，请先退出正在运行的 mcpm 进程。

### macOS 和 Linux（sh）

需要 `curl`、`unzip`，以及 `sha256sum` 或 `shasum`。

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.sh | sh -s -- v0.3.0
```

如果 `~/.local/bin` 尚未加入 PATH，在 shell 配置文件中添加下面一行：zsh 使用 `~/.zshrc`，bash 使用 `~/.bashrc`。

```sh
export PATH="$HOME/.local/bin:$PATH"
```

重新加载配置或打开新终端。安装器会在需要时提示，不自动修改 shell 配置文件。

卸载：

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.sh | sh -s -- --uninstall
```

如需通过 GitHub URL 前缀代理下载（`--proxy` / `-Proxy`），见 [GitHub URL 前缀代理参数](scripts/README.md#github-url-prefix-proxy)。

### 升级、修复与卸载行为

- 重新安装即可升级、降级或修复。安装目录已有内容时，须确认替换并删除该目录原有的全部内容；拒绝则不下载、不替换。
- 安装器验证 ZIP 的 SHA-256，执行解包后的 `mcpm-tools debug validate --exact`，并检查程序版本。安装成功后运行 `mcpm-tools debug hello`。
- 文件先暂存并备份，替换失败时尝试回滚。如果回滚未完成，会保留备份并报告位置，请先恢复安装再清理备份。
- 同一时间只允许一个安装器运行。Unix 安装器被中断后，确认没有安装器运行才可删除提示的 `.install-lock` 目录；残留 `.stage.*` 目录可能包含恢复备份。
- 卸载删除登记的程序和附带产物、属于该安装的 Unix 链接，以及安装器添加的 Windows PATH 项；保留其他文件和原先已有的 PATH 项。
- 卸载保留配置、缓存、日志和项目数据。

### 已有安装与 SSH

- 保留旧 Unix 安装 `/usr/local/bin/mcpm`。若它优先于新程序被找到，请检查 PATH，或确认来源后显式删除旧程序。
- 确认替换后，位于 `%LOCALAPPDATA%\Programs\mcpm` 内的旧版程序也会删除。安装目录之外的程序和原先已有的 PATH 项保持不变。
- 非交互 SSH 会话可能不会加载 shell 配置。安装器会将 `kaccod` 位置记录到 Unix 的 `~/.kacco/daemon.path` 或 Windows 的 `%LOCALAPPDATA%\kacco\daemon.path`。未指定 `--ssh-daemon` 时，SSH 读取远端主机的记录；文件不存在仅发出 warning 并尝试远端 PATH，fallback 也失败才报错。详见[远端程序查找](crates/kacco/kaccod/docs-zh/README.md#远端程序查找)。

### 手动安装

[发布附件](https://github.com/hitszosa/mcpm/releases)的 ZIP 安装包包含 `bin/` 和 `manifest.json`：

- macOS/Linux：`mcpm-PLATFORM-ARCH[-LIBC].zip`。
- Windows：`mcpm-windows-x86_64.zip`。
- 每个安装包附带对应的 `.sha256` 文件。Linux 提供 glibc 和 musl 两类产物，安装脚本选择 musl。

解压后将 `bin` 加入 PATH，并运行 `mcpm-tools debug validate` 检查解包文件。
