<div align="center">

# mcpm

### mc package manager — CLI/TUI Minecraft Server, Velocity Cluster & Mod Manager

[![CI](https://img.shields.io/github/actions/workflow/status/hitszosa/mcpm/build.yml?branch=main&label=CI&style=flat-square)](https://github.com/hitszosa/mcpm/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/hitszosa/mcpm?include_prereleases&sort=semver&label=release&color=2563EB&style=flat-square)](https://github.com/hitszosa/mcpm/releases)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-10B981?style=flat-square)](#installation)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-EA580C?style=flat-square)](./Cargo.toml)
[![License: GPL-3.0](https://img.shields.io/github/license/hitszosa/mcpm?style=flat-square)](./LICENSE)

[简体中文](./README-zh.md) · [Highlights](#highlights) · [Roadmap](#roadmap) · [Installation](#installation) · [Command Reference](./crates/mcpm/docs/README.md) · [Backend Operations](./crates/kacco/kacco/docs/README.md)

</div>

---

**mcpm** is a CLI/TUI tool for local and SSH remote hosts to create, configure, supervise, and orchestrate Minecraft servers, Velocity clusters, and mods in one place.

> [!NOTE]
> This project is still in early development. Some commands and configuration schemas may evolve across releases.

## Highlights

### 1. Automatic Server Download & Installation from Mirrors

- Supports mod loaders (`Forge` / `NeoForge` / `Fabric`), plugin server cores (`Paper` / `Purpur` / `Folia` / `Leaves`), and `Velocity` proxy nodes.
- Supports customizable download mirror order.

```sh
mcpm new ./neoforge --version 1.20.1 --loader neoforge   # Create a NeoForge server
mcpm new ./paper --loader paper --eula                   # Create a Paper server
mcpm node new ./proxy                                    # Create a Velocity proxy node
```

![Automatic download and installation of a NeoForge server from mirrors](./docs/assets/mirror-install.png)

### 2. Inline TUI Console & Dynamic Command Hints

- Minecraft Server dynamic command hints are automatically parsed from `/help` and executed over RCON.
- Built-in command hints for Velocity nodes.

![Inline TUI console with dynamic command hints](./docs/assets/tui-console-hints.jpg)

### 3. Attach / Detach Anytime Without tmux, with Multi-Listener Support

Each managed server or proxy node runs under an independent background daemon (shim) detached from your terminal lifecycle, removing the need to manage tmux or screen sessions:

- **Attach and detach freely**: start detached with `-D`, detach anytime via `@detach` or `Ctrl+D`, and reconnect whenever needed with `mcpm attach`.
- **Real-time multi-listener collaboration**: multiple terminals can `attach` to the same running instance simultaneously; commands and output are streamed live to every listener with clear attribution when executed by another listener.

```sh
mcpm launch ./server -D -w done             # Launch detached and wait until ready
mcpm attach ./server                        # Attach to the console anytime (@detach / Ctrl+D to detach)
mcpm --ssh 'ssh user@host' attach /srv/mc   # Attach to remote servers the same way
```

### 4. Velocity Cluster Orchestration & Live Status Panel

![Velocity cluster management and live dynamic status panel](./docs/assets/velocity-cluster-panel.jpg)

### 5. Automation-Friendly CLI for Scripts & AI Agents

Every command natively supports **TUI / Console / Raw** output modes—the first two are tailored for human readability, while Raw is built for reliable machine parsing.

Combined with event-driven waiting (`launch -D -w`, `wait`), non-interactive command execution (`exec`), cursor-resumable log inspection (`logs`), and structured status queries (`status`), mcpm fits naturally into CI scripts and AI agent workflows:

```sh
mcpm launch ./server -D -w done          # Launch in background and block until Done
mcpm status ./server --raw -H            # Emit TSV status with headers for scripts / agents
mcpm exec -s ./server "list"             # Execute commands non-interactively via RCON / stdin
mcpm logs ./server -n 50 --raw           # Read raw logs (supports cursor-based incremental reads)
mcpm stop ./server -t 60s --kill-on-timeout
```

<details>
<summary>View command overview (<code>mcpm --help</code>)</summary>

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

### And Much More

- **Managed `authlib-injector`**: automatic download, SHA verification, JAR policy control (`--auth-jar-policy`), and duplicate `-javaagent` detection for both Minecraft servers and Velocity nodes.
- **Structured configuration & per-launch overrides**: declare JVM, garbage collector, and launch settings in `conf.toml` / `launch.toml` / `node.toml` with automatic argument composition; override options temporarily on launch via `-m` / `-G` / `-p` / `-A` / `-O` for fast debugging.
- **Conditional auto-restart & crash analysis**: supports `simple`, exponential `backoff`, and `CEL` expression restart policies, with specialized handling for crash types such as ServerWatchdog hangs.
- **Mod inspection, dependency graphs & snapshots**: inspect mod metadata, build dependency graphs with static conflict checks, search/download/reverse-identify projects on CurseForge and Modrinth, and back up or switch complete mod sets with `stash`.
- **SSH connection multiplexing & Remote workspaces**: multiplex a single SSH tunnel via `kaccod` to manage remote servers directly from your local machine.

See the [Command Reference](./crates/mcpm/docs/README.md) or run `mcpm --help` for full usage and options.

---

## Roadmap

- ✅ Basic Minecraft Server operations and management
  - ✅ Managed daemon with status monitoring and lifecycle control
  - ✅ Highly configurable conditional auto-restart policies (`simple` / `backoff` / `CEL`)
  - ✅ Interactive console with anytime attach/detach, multi-listener support, and dynamic command hints
  - ✅ Command execution via RCON and stdin
  - ✅ One-off temporary argument overrides
  - ✅ SSH connection multiplexing and remote management via `kaccod` (Remote workspaces)
- ✅ Velocity proxy & cluster management
  - ✅ One-click creation, registration, and operation of Velocity nodes (`node.toml` and top-level auto-routing)
  - ✅ Declarative `[cluster]` orchestration (automatic port pool, lossless `velocity.toml` sync, cascading stop policies, and `reload`)
  - ✅ Live cluster topology and dynamic status panel with quick subserver switching and direct `@route` targeting
- ✅ Rapid Minecraft Server creation and configuration
  - ✅ Configure startup and JVM settings with structured files (`conf.toml` & `launch.toml`)
  - ✅ One-click configuration and managed installation of [authlib-injector](https://github.com/yushijinhun/authlib-injector) (for both Minecraft Server and Velocity nodes)
  - ✅ One-click creation of vanilla servers, mod loaders (Forge / NeoForge / Fabric), and plugin server cores (Paper / Purpur / Folia / Leaves)
  - ✅ One-click mod loader installation on an existing vanilla server
- ⬜ Mod & plugin management
  - ✅ Quickly inspect mod metadata for a server or any directory
  - ✅ Dependency analysis, mod dependency graph construction, and static conflict checking
  - ✅ Search, download, and reverse lookup of CurseForge / Modrinth projects from local mods
    - ⬜ Automated batch mod updates from CurseForge / Modrinth with conflict checking
  - ✅ Version management, backup, and replacement for the mods directory (`stash`)
  - ⬜ Automated mod dependency resolution and installation
  - ⬜ Plugin management (metadata parsing, dependency analysis, and management for Paper / Velocity plugins)
  - ⬜ One-click installation of server packs from CurseForge / Modrinth modpacks
  - ⬜ Automatic mod synchronization between server and client, including automated setup of a web service for auto-updating modpacks

---

## Installation

Install preview release [v0.3.0](https://github.com/hitszosa/mcpm/releases/tag/v0.3.0) (preview releases now use `0.x.y` directly instead of `0.1.0-rcX` / `0.1.0-dev.xxx`).
The installer supports **v0.1.0-rc1 and newer**; versions earlier than `v0.1.0-rc1` are not supported and are rejected before downloading.
All six executables and bundled artifacts are installed together: `mcpm`, `mcpm-server`, `mcpmc`, `mcpm-client`, `mcpm-tools`, and `kaccod`.

| System | Architectures | Program location | PATH entry |
| --- | --- | --- | --- |
| Windows | x64 | `%LOCALAPPDATA%\Programs\mcpm\bin` | Added to the current user's PATH and current PowerShell session |
| macOS | Intel, Apple Silicon | `~/.local/share/mcpm/bin` | Links in `~/.local/bin` |
| Linux | x86_64, ARM64 | `~/.local/share/mcpm/bin` | Links in `~/.local/bin`; statically linked musl executables |

Installation does not require administrator privileges. Configuration, caches, and logs remain under `~/.mcpm`; project-local `.mcpm` directories are independent of the program installation.

### Windows (PowerShell 5.1 or later)

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.ps1))) -Version v0.3.0
```

Uninstall:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.ps1))) -Uninstall
```

PATH changes apply to the current PowerShell session and newly opened terminals. Other existing terminals need to be reopened. Close running mcpm processes before upgrading if Windows reports files in use.

### macOS and Linux (sh)

Requires `curl`, `unzip`, and either `sha256sum` or `shasum`.

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.sh | sh -s -- v0.3.0
```

If `~/.local/bin` is not already on PATH, add the following line to your shell configuration (`~/.zshrc` for zsh or `~/.bashrc` for bash):

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Reload that configuration or open a new terminal. The installer prints this instruction when necessary and does not edit shell configuration files.

Uninstall:

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.3.0/scripts/install.sh | sh -s -- --uninstall
```

To use a GitHub URL-prefix proxy (`--proxy` / `-Proxy`), see [proxy options](scripts/README.md#github-url-prefix-proxy).

### Upgrade, repair and uninstall behavior

- Reinstall to upgrade, downgrade, or repair. If the installation directory already contains files, confirm replacing and deleting all its previous contents. Declining does not download or replace anything.
- The installer verifies the ZIP's SHA-256, runs `mcpm-tools debug validate --exact` on the extracted suite, and checks executable versions. It runs `mcpm-tools debug hello` after setup succeeds.
- File replacement is staged, with backup and rollback on failure. If rollback cannot finish, the installer retains the backup and reports its location. Do not delete it before recovering the installation.
- Concurrent installers are refused. After an interrupted Unix installer, remove the reported `.install-lock` directory only after checking that no installer is running; retained `.stage.*` directories may contain a recovery backup.
- Uninstall removes recorded executables and artifacts, owned Unix links, and Windows PATH entries added by the installer. Other files and preexisting PATH entries are retained.
- Uninstall preserves configuration, caches, logs, and project data.

### Existing installations and SSH

- Previous Unix installations in `/usr/local/bin/mcpm` are kept. If one shadows the new command, review PATH or remove that old executable explicitly after confirming its origin.
- A previous Windows executable inside `%LOCALAPPDATA%\Programs\mcpm` is removed on approved replacement. Preexisting PATH entries and executables outside the installation directory are preserved.
- Noninteractive SSH sessions may not load your shell configuration. Installers record `kaccod` in `~/.kacco/daemon.path` on Unix or `%LOCALAPPDATA%\kacco\daemon.path` on Windows. Without an explicit `--ssh-daemon`, SSH reads the remote host's record; a missing file warns and falls back to remote PATH. If that fallback also fails, the command reports an error. See [remote discovery](crates/kacco/kaccod/docs/README.md#remote-executable-discovery).

### Manual installation

[Release assets](https://github.com/hitszosa/mcpm/releases) for the ZIP layout include `bin/` and `manifest.json`:

- macOS/Linux: `mcpm-PLATFORM-ARCH[-LIBC].zip`.
- Windows: `mcpm-windows-x86_64.zip`.
- Each archive has a matching `.sha256` file. Linux provides glibc and musl variants; the install script selects musl.

Extract the suite and add its `bin` directory to PATH. Run `mcpm-tools debug validate` to check the extracted files.
