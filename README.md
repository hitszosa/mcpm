<div align="center">

# mcpm

### mc package manager — CLI/TUI Minecraft Server & Mod Manager

[![CI](https://img.shields.io/github/actions/workflow/status/hitszosa/mcpm/build.yml?branch=main&label=CI&style=flat-square)](https://github.com/hitszosa/mcpm/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/hitszosa/mcpm?include_prereleases&sort=semver&label=release&color=2563EB&style=flat-square)](https://github.com/hitszosa/mcpm/releases)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-10B981?style=flat-square)](#installation)
[![Rust](https://img.shields.io/badge/Rust-2024_Edition-EA580C?style=flat-square)](./Cargo.toml)
[![License: GPL-3.0](https://img.shields.io/github/license/hitszosa/mcpm?style=flat-square)](./LICENSE)

[简体中文](./README-zh.md) · [Installation](#installation) · [Command Reference](./crates/mcpm/docs/README.md) · [Backend Operations](./crates/kacco/docs/README.md) · [Legacy Dev Guide](./crates/mcpm/docs/legacy/dev/README.md)

</div>

---

This project is a CLI/TUI tool aimed at providing the following capabilities:

- ✅ Basic Minecraft Server operations and management
  - ✅ Minecraft Server daemon with status monitoring and lifecycle management
  - ✅ Highly configurable auto-restart policies
  - ✅ Console frontend that can attach/detach at any time
  - ✅ Dynamic command suggestions in the console frontend
  - ✅ RCON-based command execution
  - ✅ One-off temporary argument overrides
- ⬜ Rapid Minecraft Server creation and configuration
  - ✅ Configure Minecraft Server settings with structured configuration files (`conf.toml` & `launch.toml`)
  - ✅ One-click configuration and automatic installation of [authlib-injector](https://github.com/yushijinhun/authlib-injector)
  - ✅ One-click creation of a Minecraft server for a specified version with modloaders such as NeoForge
  - ✅ One-click modloader installation on an existing vanilla server
  - ⬜ Automated management for plugin servers such as Paper
  - ⬜ Automated Velocity-based server network management panel
- ⬜ Mod management
  - ✅ Quickly inspect mod metadata for a server or any directory
  - ✅ Dependency analysis, mod dependency graph construction, and static conflict checking
  - ✅ Reverse lookup of CurseForge / Modrinth projects from local mods
    - ⬜ Automated batch mod updates from CurseForge / Modrinth with conflict checking
  - ✅ Version management, backup, and replacement for the mods directory
  - ⬜ Automated mod downloading and installation
  - ⬜ One-click installation of server packs from CurseForge / Modrinth modpacks
  - ⬜ Automatic mod synchronization between server and client, including automated setup of a web service for auto-updating modpacks

> [!NOTE]
> This project is still in early development. The command reference is currently difficult to read and will be improved over time.

## Installation

Install preview release [v0.1.5](https://github.com/hitszosa/mcpm/releases/tag/v0.1.5) (preview releases now use `0.1.x` directly instead of `0.1.0-rcX` / `0.1.0-dev.xxx`).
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
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.1.5/scripts/install.ps1))) -Version v0.1.5
```

Uninstall:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/hitszosa/mcpm/v0.1.5/scripts/install.ps1))) -Uninstall
```

PATH changes apply to the current PowerShell session and newly opened terminals. Other existing terminals need to be reopened. Close running mcpm processes before upgrading if Windows reports files in use.

### macOS and Linux (sh)

Requires `curl`, `unzip`, and either `sha256sum` or `shasum`.

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.1.5/scripts/install.sh | sh -s -- v0.1.5
```

If `~/.local/bin` is not already on PATH, add the following line to your shell configuration (`~/.zshrc` for zsh or `~/.bashrc` for bash):

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Reload that configuration or open a new terminal. The installer prints this instruction when necessary and does not edit shell configuration files.

Uninstall:

```sh
curl -fsSL https://raw.githubusercontent.com/hitszosa/mcpm/v0.1.5/scripts/install.sh | sh -s -- --uninstall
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
- Noninteractive SSH sessions may not load your shell configuration. Installers record `kaccod` in `~/.kacco/daemon.path` on Unix or `%LOCALAPPDATA%\kacco\daemon.path` on Windows. Without an explicit `--ssh-daemon`, SSH reads the remote host's record; a missing file warns and falls back to remote PATH. If that fallback also fails, the command reports an error. See [remote discovery](crates/kaccod/docs/README.md#remote-executable-discovery). Unmigrated mods/cache commands still require remote `mcpm-tools`.

### Manual installation

[Release assets](https://github.com/hitszosa/mcpm/releases) for the ZIP layout include `bin/` and `manifest.json`:

- macOS/Linux: `mcpm-PLATFORM-ARCH[-LIBC].zip`.
- Windows: `mcpm-windows-x86_64.zip`.
- Each archive has a matching `.sha256` file. Linux provides glibc and musl variants; the install script selects musl.

Extract the suite and add its `bin` directory to PATH. Run `mcpm-tools debug validate` to check the extracted files.
