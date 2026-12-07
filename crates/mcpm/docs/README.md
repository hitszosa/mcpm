# mcpm command documentation

mcpm manages Minecraft servers, Velocity proxy nodes, clients, mods, and caches.

[简体中文](../docs-zh/README.md)

## Entry points

| Executable | Scope | Example |
| --- | --- | --- |
| `mcpm`, `mcpm-server` | Server commands, `node` command family, and auto-routing (`info`, `launch`, `attach`, `status`, `reload`, `logs`, `exec`, `stop`, `kill`, `wait`) | `mcpm status` / `mcpm node new ./proxy` |
| `mcpmc`, `mcpm-client` | Local client command family | `mcpmc list` |
| `mcpm-tools` | Complete command tree (`server`, `node`, `client`, `mods`, `cache`, `crash-report`, `customize`, `debug`) | `mcpm-tools node info ./proxy` |
| `kaccod` | Remote execution and SSH multiplexing daemon | See [kaccod docs](../../kaccod/docs/README.md) |

## Documentation map

| Document | Scope |
| --- | --- |
| [Server commands](server/README.md) | Server creation, registration, configuration updates, operations, automation, and stash snapshots. |
| [Node commands (Velocity)](node/README.md) | Velocity proxy creation, manual/remote registration, `node.toml` configuration, `[cluster]` orchestration, live topology status, `reload`, operations, and top-level auto-routing. |
| [Mod commands](mods/README.md) | Standalone mod inspection (`list`, `info`, `deps`, `digest`), lifecycle (`enable`, `disable`, `remove`), dependency check and graph (`check`, `dep-graph`), caching, backups, and [remote mod sources](mods/source.md). |
| [Legacy command reference](legacy/README.md) | Reference docs not yet migrated to the new layout (`client`, `cache`, `customize`, and others). |
| [Recursive command help: `debug all-help`](debug/all-help.md) | Export long help for every command in the active binary. |
| [kaccod](../../kaccod/docs/README.md) | Remote worker (`serve`) and local SSH connection multiplexer (`link`). |
| [Backend modules](../../kacco/docs/README.md) | Backend operations and workspace conventions (developer reference). |

> Run `mcpm-tools debug hello` for a concise quick start on server setup, migration, and launch.

## Common options

The server and Tools entry points accept the following options before or after a subcommand. Individual commands define which options apply; check each page or `--help`.

| Option | Description |
| --- | --- |
| `--ssh <COMMAND>` | SSH connection command (for example `ssh -i key user@host`). Target paths are resolved on that host. |
| `--ssh-daemon <PATH>` | Remote `kaccod` path; requires `--ssh`. Defaults to the remote installation record, then `PATH`. |
| `--log-level <LEVEL>` | Diagnostic level on stderr: `off`, `error`, `warn`, `info`, `debug`, `trace`. Falls back to `MCPM_LOG_LEVEL`, then `warn`. |
| `--remote-logs` | Forward remote logs to local stderr (filtered by `--log-level`; remote errors are always shown). |
| `--raw` | Force Raw output mode. |
| `-h`, `--help` | Print command help. |
| `-V`, `--version` | Print short version (`-V`) or detailed build metadata (`--version`). |

Notes:

- **SSH requirements**: uses non-interactive key or `ssh-agent` authentication; accept unknown host keys manually first. Windows SSH hosts must use `cmd` as the default shell. Connection failure never falls back to local execution.
- **Diagnostics**: stderr logs prefix the source crate before the severity (for example `[kacco-lib] INFO …`); local log files record full module paths.

## Output modes

All commands support **Console** and **Raw**; commands with interactive views default to **TUI** in a terminal:

| Mode | Selection | Behavior |
| --- | --- | --- |
| **TUI** | Default in a terminal when supported | Interactive local interface; pass `--no-ui` to leave TUI. |
| **Console** | Default on terminal stdout (or `--no-ui`) | Styled, human-readable text using the active theme. |
| **Raw** | `--raw`, or redirected/piped stdout | No interaction, colors, or framing; emits TSV or raw bytes for scripting. |

- Progress indicators, notices, warnings, and diagnostics always write to **stderr** so stdout stays clean.
- Setting `NO_COLOR` disables colors while keeping Console layout; Raw mode is always unstyled.

## Execution model

```mermaid
flowchart LR
    subgraph local_host["Local machine"]
        cmd["mcpm command"] --> exe["Executor"]
        exe -->|"Local / Shallow"| local["Local Operation::run"]
        exe -->|"Remote Host"| link["kaccod link"]
        local --> localdata["Local registration / target data"]
    end
    subgraph remote_host["Remote host"]
        serve["kaccod serve"] --> remote["Remote Operation::run"]
        remote --> remotedata["Remote target data"]
    end
    link -->|"Reuse SSH connection"| serve
```

### Components

| Component | Responsibility |
| --- | --- |
| **mcpm** | Argument parsing, target selection, interaction, and terminal presentation. |
| **Operation** | Backend unit of work, classified as **Shallow** (local registration data only) or **Host** (target-host files and processes). |
| **Executor** | Runs locally or delegates to remote `kaccod` based on explicit `--ssh` or local workspace registration. |
| **kaccod link / serve** | Reuses one local SSH connection per target and runs multiple operations on the remote host. |

### Coverage

- **Runs on `Operation + Executor + kaccod`**: all remote/Host-capable commands, including all `server` and `node` commands, `mods`, `cache`, `crash-report`, and `debug lock`. Remote hosts only need `kaccod`.
- **Local-only commands**: `client` (`list`, `check`, `launch`), `customize`, and local `debug` utilities (`hello`, `palette`, `all-help`, `validate`) run purely locally and do not accept `--ssh`.

## Terms

| Term | Meaning |
| --- | --- |
| **Host** | Machine that holds the target files or runs the server/node (local machine or SSH remote). |
| **Server directory** | Directory containing Minecraft server files registered through `new` or `init`. |
| **Local Server** | Server workspace of type `"server"` (version 1 `"local"` and legacy directories without `.mcpm/mcpm.json` are also treated as Local Server). |
| **Velocity Node** | Proxy workspace of type `"node"` containing `.mcpm/node.json` and `node.toml`, managed through `mcpm node` or auto-routed top-level commands. |
| **Remote workspace** | Lightweight local directory storing `.mcpm/remote.json` (SSH connection and remote path); whether the remote target is a Server or Node is resolved on the remote Host. |
| **Registration** | Workspace type (`.mcpm/mcpm.json` v2: `"server"`, `"node"`, or `"remote"`), remote connection (`.mcpm/remote.json`), and domain identity (`.mcpm/server.json` or `.mcpm/node.json`). |
| **Loader** | Server mod loader (`fabric`, `forge`, `neoforge`) or standalone plugin core (`paper`, `purpur`, `folia`, `leaves`); `vanilla` denotes an unmodded server. |
| **kaccod / link** | Remote worker (`kaccod serve`) and local SSH connection multiplexer (`kaccod link`). |
