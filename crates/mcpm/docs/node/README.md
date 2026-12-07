# Node commands (Velocity)

The `node` command family creates, registers, inspects, and operates Velocity proxy nodes, both standalone and as declarative multi-tier `[cluster]` topologies. See [README](../README.md) for general terminology, global options, and output modes.

[简体中文](../../docs-zh/node/README.md)

## Entry points

All three entry points expose the same `node` subcommands; examples below use `mcpm node`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm node <command>` |
| `mcpm-server` | `mcpm-server node <command>` |
| `mcpm-tools` | `mcpm-tools node <command>` |

Global options (`--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, `--remote-logs`) work across every `node` command.

## Command map

### Setup & Inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node new` | Download a verified Velocity build and initialize a new or empty directory with `.mcpm/node.json` and `node.toml`. | [Setup: new, init, info](setup.md#mcpm-node-new) |
| `node init` | Register an existing local Velocity directory manually or create a Remote workspace pointing to one. | [Setup: new, init, info](setup.md#mcpm-node-init) |
| `node info` | Display Velocity node identity, `node.toml` presence, read-only `velocity.toml` summary, optional `[cluster]` configuration summary, and optional startup command. | [Setup: new, init, info](setup.md#mcpm-node-info) |

### Node Operations

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node launch` | Start a managed Velocity proxy (recursively orchestrating `[cluster]` children unless `--no-cluster` is passed); attaches by default (showing a framed dynamic status panel in TUI), `-D` detaches, `-D -w done` waits until ready. | [Operations](operations.md#mcpm-node-launch) |
| `node attach` | Connect to a running Velocity proxy to view live logs, status, and send commands interactively. | [Operations](operations.md#mcpm-node-attach) |
| `node status` | Read-only check of lifecycle state, PID, proxy port binding, Java TCP listeners, and live `[cluster]` topology graph (`-d`/`--dynamic` for inline live monitoring; `--no-graph` for root-only status). | [Operations](operations.md#mcpm-node-status) |
| `node reload` | Reconcile direct `[cluster.servers]` children, synchronize `velocity.toml`, and send `velocity reload` to a running proxy (single-layer; pass `--no-start` to skip starting stopped children). | [Operations](operations.md#mcpm-node-reload) |
| `node logs` | Read-only log inspection or `-f` live follow, including retained logs from the last exited run and cursor resume. | [Operations](operations.md#mcpm-node-logs) |
| `node exec` | Send Velocity console commands non-interactively over stdin; requires `Done` by default. | [Operations](operations.md#mcpm-node-exec) |
| `node stop` | Send `shutdown` to stop a running proxy gracefully (applying `onStop` cluster child policies) or cancel a pending auto-restart; waits for exit by default. | [Operations](operations.md#mcpm-node-stop) |
| `node kill` | Force-terminate Java immediately or cancel a pending auto-restart (never stops cluster children). | [Operations](operations.md#mcpm-node-kill) |
| `node wait` | Event-driven read-only wait until `done` or `exited`. | [Operations](operations.md#mcpm-node-wait) |

### Configuration

| Document | Scope |
| --- | --- |
| [`node.toml` configuration reference](config.md) | Complete `node.toml` schema (including `[cluster]` / `[cluster.servers]`), CLI shortcuts, auto-restart rules, and relationship with native `velocity.toml`. |

## Top-level auto-routing

Ten top-level `mcpm` commands support Velocity Node workspaces directly, whether accessed locally, through `--ssh`, or through a Remote workspace:

| Command | `mcpm <cmd>` on a Server | `mcpm <cmd>` on a Node | `mcpm node <cmd>` |
| --- | --- | --- | --- |
| `info` | Displays Minecraft Server info | Auto-routes to Velocity Node info (rejects `-u`/`--upgrade`) | Requires a Node workspace |
| `launch` | Launches Minecraft Server (attaches by default; rejects `--no-cluster`) | Auto-routes to Velocity Node/cluster launch (attaches by default with framed dynamic status panel in TUI; supports `-A`/`--auth`, `--auth-jar-policy`, `--mirrors`, `--mirror-timeout`; rejects `--world`, `-c`/`--communication`, `-w rcon`, and Server-only `-O` keys) | Requires a Node workspace |
| `attach` | Attaches to Minecraft Server | Auto-routes to Velocity Node attach (`@stop` and `Ctrl+C` send `shutdown`) | Requires a Node workspace |
| `status` | Displays Server status (with RCON/crash fields; rejects `-d`/`--dynamic` and `--no-graph`) | Auto-routes to Node status, cluster topology graph, or `-d`/`--dynamic` live monitor | Requires a Node workspace |
| `reload` | Rejected (Velocity Node only) | Single-layer Velocity/cluster reload | Requires a Node workspace |
| `logs` | Inspects/follows Server logs | Auto-routes to Node logs | Requires a Node workspace |
| `exec` | Runs Server command (RCON or stdin) | Auto-routes to Node stdin command (rejects `-r`/`--require-rcon`) | Requires a Node workspace |
| `stop` | Sends `stop` | Auto-routes to Node graceful stop (sends `shutdown` and applies cluster `onStop` policies) | Requires a Node workspace |
| `kill` | Force-kills Server or cancels restart | Auto-routes to Node force-kill or cancels restart | Requires a Node workspace |
| `wait` | Waits for `done`, `rcon`, or `exited` | Auto-routes to Node wait (rejects `-u rcon`) | Requires a Node workspace |

Commands that do **not** auto-route:

- **`mcpm new` and `mcpm init`**: always create or register Minecraft Servers. Use `mcpm node new` and `mcpm node init` for Velocity Nodes.
- **`mcpm add-loader`, `mcpm mods`, and `mcpm stash`**: Minecraft Server only; targeting a Velocity Node returns an explicit error.

## Common workflows

### Create and run interactively

```sh
mcpm node new ./proxy
mcpm launch ./proxy
```

### Scripted CLI automation

```sh
mcpm node new ./proxy -y
mcpm launch ./proxy -D -w done
mcpm status ./proxy
mcpm exec -s ./proxy "velocity info"
mcpm logs ./proxy -n 50
mcpm stop ./proxy -t 60s --kill-on-timeout
```

### Declarative cluster workflow

```sh
mcpm launch ./proxy -D -w done         # starts [cluster.servers] children, syncs velocity.toml, starts Velocity
mcpm status ./proxy                    # renders root status + live cluster topology tree
mcpm reload ./proxy                    # reconciles direct children after editing node.toml and reloads Velocity
mcpm stop ./proxy                      # shuts down Velocity and stops owned/always children
```

## Target selection & workspace layout

When the target path is omitted, commands default to the current directory `.`. With explicit `--ssh`, paths resolve on the remote Host; otherwise, targeting a Remote workspace follows its saved remote connection. Inside a cluster node directory, `@route[/subroute...]` addresses managed child servers/nodes by static topology without requiring ancestor Velocity nodes to be running (use `./@name` for a local directory starting with `@`).

| How to specify the target | Commands |
| --- | --- |
| Positional `[PATH]` | `node new`, `node init`, `node info`, `node launch`, `node attach`, `node status`, `node reload`, `node logs`, `node stop`, `node kill`, `node wait` |
| `-s` / `--server <PATH>` | `node exec` |

### Three workspace types

Every mcpm workspace declares its type in `.mcpm/mcpm.json` (version 2):

| `type` | Local files | Purpose |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`, `launch.toml`, `conf.toml` | Local Minecraft Server |
| `"node"` | `.mcpm/node.json`, `node.toml` | Local Velocity Node |
| `"remote"` | `.mcpm/remote.json` | Connection stub (`ssh`, `ssh_daemon`, `path`) pointing to a remote Server or Node |

Key workspace rules:

- **Remote stubs do not cache remote type**: `.mcpm/remote.json` stores only the SSH connection and remote path. Whether the remote directory is a Server or a Node is determined directly on the remote Host.
- **No cross-type conversion**: `server`, `node`, and `remote` workspaces cannot be converted into another type in place, even with `--force`.
- **Backward compatibility**: existing version 1 manifests (`"local"` and `"remote"`) and legacy Server directories without `.mcpm/mcpm.json` continue to work. A directory missing `.mcpm/mcpm.json` that contains `.mcpm/node.json`, `node.toml`, or `.mcpm/remote.json` fails with an error rather than being treated as a Server.

## Shared output conventions

- Every command supports **Console** and **Raw** (`--raw` or redirected stdout). `launch` and `attach` default to **Inline TUI** in a terminal.
- Progress indicators, notices, warnings, and diagnostics write to **stderr** so stdout stays clean.
- Setting `NO_COLOR` disables terminal colors while preserving Console layout.
