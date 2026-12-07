<div align="center">

# mcpm

### mc package manager — 命令行 / TUI Minecraft 服务器与 Mod 管理工具

[![CI](https://img.shields.io/github/actions/workflow/status/hitszosa/mcpm/build.yml?branch=main&label=CI&style=flat-square)](https://github.com/hitszosa/mcpm/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/hitszosa/mcpm?include_prereleases&sort=semver&label=release&color=2563EB&style=flat-square)](https://github.com/hitszosa/mcpm/releases)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-10B981?style=flat-square)](#安装)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-EA580C?style=flat-square)](./Cargo.toml)
[![License: GPL-3.0](https://img.shields.io/github/license/hitszosa/mcpm?style=flat-square)](./LICENSE)

[English](./README.md) · [安装](#安装) · [命令手册](./crates/mcpm/docs-zh/README.md) · [Backend operation 文档](./crates/kacco/docs-zh/README.md) · [旧版开发手册](./crates/mcpm/docs-zh/legacy/dev/README.md)

</div>

---

该项目是一个命令行/TUI 工具，旨在提供以下能力：

- ✅ Minecraft Server 的基本运维管理
  - ✅ 支持状态监测和生命周期管理的 Minecraft Server 守护进程
  - ✅ 高度可配置化的自动重启策略
  - ✅ 可以随时 attach/detach 的控制台前端
  - ✅ 控制台前端动态命令提示
  - ✅ 基于 RCON 的命令执行
  - ✅ 一次性临时参数覆盖
- ⬜ Minecraft Server 的快速创建与配置
  - ✅ 使用结构化配置文件（`conf.toml` & `launch.toml`）配置 Minecraft Server 参数
  - ✅ 一键配置、自动安装 [authlib-injector](https://github.com/yushijinhun/authlib-injector)
  - ✅ 一键创建指定版本的 Minecraft 服务器并安装 NeoForge 等 modloader
  - ✅ 在已有原版服务器上一键安装 modloader
  - ⬜ 支持 Paper 等插件端的自动管理
  - ⬜ 支持基于 Velocity 的自动群组服管理面板
- ⬜ mods 管理
  - ✅ 快速浏览服务器或任意目录内的 mods 信息
  - ✅ 依赖分析，构建 mods 依赖图，静态检查 mods 冲突
  - ✅ 根据本地 mods 倒查 CurseForge / Modrinth 项目
    - ⬜ 从 CurseForge / Modrinth 自动批量化更新 mods 并检查冲突
  - ✅ mods 目录版本管理，备份替换
  - ⬜ mods 自动下载和安装
  - ⬜ 一键安装 CurseForge / Modrinth 整合包提供的 server pack
  - ⬜ 在服务端/客户端之间自动同步 mods，并支持自动配置自动更新整合包的 Web 服务

> [!NOTE]
> 该项目仍在早期开发中。命令手册目前可读性较差，会择时完善。

## 安装

安装测试版本 [v0.2.0](https://github.com/hitszosa/mcpm/releases/tag/v0.2.0)（测试版不再使用 `0.1.0-rcX` / `0.1.0-dev.xxx` 格式，直接使用 `0.x.y`）。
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
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.2.0/scripts/install.ps1))) -Version v0.2.0
```

卸载：

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.2.0/scripts/install.ps1))) -Uninstall
```

PATH 对当前 PowerShell 和之后新开的终端生效，其他已打开的终端需要重新打开。升级时如提示文件被占用，请先退出正在运行的 mcpm 进程。

### macOS 和 Linux（sh）

需要 `curl`、`unzip`，以及 `sha256sum` 或 `shasum`。

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.2.0/scripts/install.sh | sh -s -- v0.2.0
```

如果 `~/.local/bin` 尚未加入 PATH，在 shell 配置文件中添加下面一行：zsh 使用 `~/.zshrc`，bash 使用 `~/.bashrc`。

```sh
export PATH="$HOME/.local/bin:$PATH"
```

重新加载配置或打开新终端。安装器会在需要时提示，不自动修改 shell 配置文件。

卸载：

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.2.0/scripts/install.sh | sh -s -- --uninstall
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
- 非交互 SSH 会话可能不会加载 shell 配置。安装器会将 `kaccod` 位置记录到 Unix 的 `~/.kacco/daemon.path` 或 Windows 的 `%LOCALAPPDATA%\kacco\daemon.path`。未指定 `--ssh-daemon` 时，SSH 读取远端主机的记录；文件不存在仅发出 warning 并尝试远端 PATH，fallback 也失败才报错。详见[远端程序查找](crates/kaccod/docs-zh/README.md#远端程序查找)。未迁移的 mods/cache 命令仍要求远端安装 `mcpm-tools`。

### 手动安装

[发布附件](https://github.com/hitszosa/mcpm/releases)的 ZIP 安装包包含 `bin/` 和 `manifest.json`：

- macOS/Linux：`mcpm-PLATFORM-ARCH[-LIBC].zip`。
- Windows：`mcpm-windows-x86_64.zip`。
- 每个安装包附带对应的 `.sha256` 文件。Linux 提供 glibc 和 musl 两类产物，安装脚本选择 musl。

解压后将 `bin` 加入 PATH，并运行 `mcpm-tools debug validate` 检查解包文件。
