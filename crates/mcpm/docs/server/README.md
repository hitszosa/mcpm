# Server commands

The Server command family creates, registers, configures, and operates Minecraft servers, covering vanilla servers, mod loaders, standalone plugin server cores, and mod snapshot and dependency management. See [Overview](../README.md) for general terminology, global options, and output modes.

[简体中文](../../docs-zh/server/README.md)

## Entry points

All three entry points provide the same server commands; examples in this directory use `mcpm`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm <command>` |
| `mcpm-server` | `mcpm-server <command>` |
| `mcpm-tools` | `mcpm-tools server <command>` |

Global options (`--format` / `--tui` / `--console` / `--tsv` / `--json`, `--ssh`, `--ssh-daemon`, `--log-level`, `--remote-logs`) apply to every server command.

## Command overview

### Creation and inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `new` | Create a vanilla server (with an optional mod loader) or a standalone plugin server core | [Create a server](new.md) |
| `init` | Register an existing local server, or create a Remote workspace pointing to a remote server | [Registration and info](basics.md#mcpm-init) |
| `info` | Inspect server identity, RCON, and configuration summary, or upgrade legacy registration via `-u` | [Registration and info](basics.md#mcpm-info) |

### Configuration

| Command | Purpose | Documentation |
| --- | --- | --- |
| `config` | Inspect, read, write, merge-patch, validate, and query configuration files from the CLI | [CLI configuration management](config-cli.md) |
| `add-loader` | Install Forge, Fabric, or NeoForge in place on a registered v5 vanilla server | [Install a mod loader](add-loader.md) |

### Operations

| Command | Purpose | Documentation |
| --- | --- | --- |
| `launch` | Launch a server in the foreground interactive console or in the background with `-D` | [Launch and attach](launch.md) |
| `attach` | Connect to a running server to view live logs and enter commands interactively | [Launch and attach](launch.md#mcpm-attach) |
| `status` | Read-only query of managed runtime state, PID, port listeners, RCON status, and listener count | [Status query](status.md) |
| `reload` | Single-layer reload of a Velocity node and reconciliation of direct `[cluster.servers]` children | [Node cluster reload](../node/reload.md#mcpm-node-reload) |
| `logs` | View a log snapshot or follow managed logs live with `-f` | [Log inspection](logs.md) |
| `exec` | Execute a single or batch of Minecraft console commands non-interactively | [Command execution](exec.md) |
| `stop` | Stop a server gracefully or cancel a pending auto-restart | [Stop, kill, and wait](control.md#mcpm-stop) |
| `kill` | Terminate the Java process immediately or cancel a pending auto-restart | [Stop, kill, and wait](control.md#mcpm-kill) |
| `wait` | Event-driven read-only wait until the server reaches `done`, `rcon`, or `exited` | [Stop, kill, and wait](control.md#mcpm-wait) |

### Mod management

| Command | Purpose | Documentation |
| --- | --- | --- |
| `stash` | Save, compare, verify, and switch complete `mods/` snapshots | [Mod snapshots (Stash)](stash.md) |
| `mods` | Inspect, cache, analyze dependencies, and search, download, and identify mods on remote platforms | [Server mod management](mods/README.md), [Server mod sources](mods/source/README.md) |

### Miscellaneous

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node` | Create, register, inspect, and operate Velocity proxy nodes | [Node commands](../node/README.md) |
| `crash-report` | Parse Minecraft crash report files (`crash-report info <FILE>`) | `mcpm crash-report --help` |
| `debug` | Quick start, terminal palette, recursive help, concurrency locks, and package verification | [Debug commands](../debug/README.md) |
| `help` | Show help for a specified subcommand | `mcpm --help` |

## Top-level auto-routing

The following 11 top-level commands automatically route to a Minecraft server or a Velocity node according to the target workspace type, across local directories, `--ssh` remote paths, and Remote workspaces:

| Top-level command | Targeting a Minecraft server | Targeting a Velocity node |
| --- | --- | --- |
| `mcpm info` | Display server info (supports `-u` upgrade) | [Node info](../node/basics.md#mcpm-node-info) |
| `mcpm config` | Manage `conf.toml` / `launch.toml` / `server.properties` | [Node configuration](../node/config-cli.md) |
| `mcpm launch` | Launch server | [Node launch](../node/launch.md#mcpm-node-launch) |
| `mcpm attach` | Attach to a running server | [Node attach](../node/launch.md#mcpm-node-attach) |
| `mcpm status` | Query server status | [Node status](../node/status.md#mcpm-node-status) |
| `mcpm reload` | Velocity nodes only | [Node cluster reload](../node/reload.md#mcpm-node-reload) |
| `mcpm logs` | Inspect or follow server logs | [Node logs](../node/logs.md#mcpm-node-logs) |
| `mcpm exec` | Execute commands over RCON or stdin | [Node command execution](../node/exec.md#mcpm-node-exec) |
| `mcpm stop` | Send `stop` for graceful shutdown | [Node stop](../node/control.md#mcpm-node-stop) |
| `mcpm kill` | Force-terminate server or cancel restart | [Node kill](../node/control.md#mcpm-node-kill) |
| `mcpm wait` | Wait for `done`, `rcon`, or `exited` | [Node wait](../node/control.md#mcpm-node-wait) |

`mcpm new`, `mcpm init`, `mcpm add-loader`, `mcpm mods`, and `mcpm stash` operate on Minecraft servers; use [`mcpm node`](../node/README.md) to create or register Velocity nodes.

## Common workflows

### Create and launch interactively

```sh
mcpm new ./server -v 1.21.4 -l fabric -e
mcpm launch ./server
```

### Scripted automation

```sh
mcpm launch ./server -D -w done
mcpm wait ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server online"
mcpm logs ./server -n 50
mcpm stop ./server -t 60s --kill-on-timeout
```

## Target selection and workspace types

### Target path

When the path argument is omitted, commands operate on the current directory `.`. When `--ssh` is passed explicitly, paths resolve on the remote host; when `--ssh` is omitted and the target is a Remote workspace, the saved SSH connection is reused automatically.

| Target argument form | Applicable commands |
| --- | --- |
| Positional `[PATH]` | `new`, `init`, `info`, `launch`, `attach`, `status`, `reload`, `logs`, `stop`, `kill`, `wait` |
| `-s`, `--server <PATH>` | `add-loader`, `config`, `exec`, `mods`, `stash` |

### Cluster child selector

Inside a Velocity node directory configured with `[cluster]` (or a Remote workspace pointing to one), `@route[/subroute...]` addresses a managed child server or nested child node directly (for example, `mcpm status @lobby` or `mcpm exec -s @minigames/bed "list"`):

- Every parent Velocity node along the path must be in the `Running` state.
- Launching a child server via `mcpm launch @<route>` applies the direct parent node's `[cluster]` port and authentication policy, and synchronizes parent routes after startup.
- For a local directory whose name starts with `@`, pass `./@name`.

### Workspace types

Each mcpm workspace records its type in `.mcpm/mcpm.json`:

| `type` | Local files | Purpose |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`, `launch.toml`, `conf.toml` | Local Minecraft server |
| `"node"` | `.mcpm/node.json`, `node.toml` | Local Velocity proxy node |
| `"remote"` | `.mcpm/remote.json` | Remote connection stub pointing to a remote Server or Node |
