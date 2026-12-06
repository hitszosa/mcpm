# Server commands

The server command family covers Minecraft server creation, registration, loader installation, interactive and automated operations, and mod snapshots. See [README](../README.md) for general terminology, global options, and output modes.

[简体中文](../../docs-zh/server/README.md)

## Entry points

All three entry points expose the same server commands; examples below use `mcpm`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm <command>` |
| `mcpm-server` | `mcpm-server <command>` |
| `mcpm-tools` | `mcpm-tools server <command>` |

## Command map

Commands follow the five sections shown by `mcpm --help`:

### Setup & Inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `new` | Create a Vanilla server (optionally with a mod loader) or a standalone server core (`paper`, `purpur`, `folia`, `leaves`) in a new or empty directory. | [Create a server](new.md) |
| `init` | Register an existing Local Server (static script recognition or manual setup) or a Remote workspace. | [Basics: info, init](basics.md) |
| `info` | Display `.mcpm/server.json` (v5) identity, RCON, and launch config summary; `-u` upgrades v1–v4 metadata. | [Basics: info, init](basics.md) |

### Configuration

| Command | Purpose | Documentation |
| --- | --- | --- |
| `add-loader` | Install Forge, Fabric, or NeoForge in place onto a registered v5 Vanilla server. | [Add a mod loader](add-loader.md) |

### Server Operations

| Command | Purpose | Documentation |
| --- | --- | --- |
| `launch` | Start a managed Java instance; attaches by default, `-D` detaches, `-D -w` waits until ready. | [Launch and attach](launch.md) |
| `attach` | Connect to a running instance to view live logs, status, and run commands interactively. | [Launch and attach](launch.md) |
| `status` | Read-only check of lifecycle state, PID, port listeners, RCON state, and active listeners. | [Server status](status.md) |
| `logs` | Read-only log inspection or `-f` live follow, including retained exited logs and cursor resume. | [Server logs](logs.md) |
| `exec` | Execute Minecraft commands non-interactively with RCON output; requires `Done` by default. | [Execute commands](exec.md) |
| `stop` | Gracefully stop a server or cancel a pending auto-restart; waits for exit by default. | [Stop, kill, and wait](control.md) |
| `kill` | Immediately terminate Java or cancel a pending auto-restart. | [Stop, kill, and wait](control.md) |
| `wait` | Event-driven read-only wait until `done`, `rcon`, or `exited`. | [Stop, kill, and wait](control.md) |

### Mod Management

| Command | Purpose | Documentation |
| --- | --- | --- |
| `stash` | Save, verify, inspect, and switch complete `mods/` snapshots (`create` / `switch` / `status` / `list` / `info` / `rename` / `delete` / `verify`). | [Stash](stash.md) |
| `mods` | Inspect, cache, verify dependencies, and query/download/identify mods from remote sources using server metadata. | [Server mods](mods.md), [Server mod sources](mods-source.md) |

### Other

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node` | Create, register, inspect, and operate Velocity proxy nodes (`mcpm node <command>`). | [Node commands](../node/README.md) |
| `crash-report` | Analyze a Minecraft crash report file (`crash-report info <FILE>`). | `mcpm crash-report --help` |
| `debug` | Export recursive help, preview terminal palette, validate installation, and debug locks. | [Recursive command help](../debug/all-help.md) |
| `help` | Show help for a specific subcommand. | `mcpm --help` |

> **Velocity Node auto-routing**: Nine top-level commands (`info`, `launch`, `attach`, `status`, `logs`, `exec`, `stop`, `kill`, `wait`) automatically detect Velocity Node workspaces on the target Host and route to Node handling while rejecting Minecraft-only flags. `new`, `init`, `add-loader`, `mods`, and `stash` never auto-route; use [`mcpm node`](../node/README.md) to create or register Velocity nodes.

## Common workflows

### Interactive setup and run

```sh
mcpm new ./server -v 1.21.4 -l fabric -e
mcpm launch -s ./server
```

### Scripted CLI automation

```sh
mcpm launch -s ./server -D -w done
mcpm wait -s ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server online"
mcpm logs -s ./server -n 50
mcpm stop -s ./server -t 60s --kill-on-timeout
```

## Target selection

When the target path is omitted, every server command defaults to the current directory `.`. With explicit `--ssh`, paths resolve on the remote host; otherwise, targeting a Remote workspace automatically follows its saved remote connection.

| How to specify the target | Commands |
| --- | --- |
| Positional `<PATH>` | `new`, `init`, `info` |
| `-s` / `--server <PATH>` | `add-loader`, `launch`, `attach`, `status`, `logs`, `exec`, `stop`, `kill`, `wait`, `mods` |
| `--server <PATH>` | `stash` |

## Shared output conventions

- Every command supports **Console** and **Raw** (`--raw` or redirected stdout); `launch` and `attach` default to **Inline TUI** on a terminal.
- Diagnostics, progress, and notices write to stderr without polluting stdout; confirmations before large listings read and write the terminal directly.
- `new`, `init`, `info`, and `add-loader` share the same server summary (identity, RCON state, and launch config status). RCON passwords are masked in the summary; `new` separately prints the full password after creating RCON settings.
