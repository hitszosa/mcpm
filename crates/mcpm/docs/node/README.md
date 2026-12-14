# Node command family (Velocity)

The `node` command family creates, registers, inspects, configures, and operates Velocity proxy nodes, supporting both standalone deployments and multi-tier cluster orchestration via `[cluster]` in `node.toml`. See the [overview](../README.md) for shared terminology, global options, and output modes.

[简体中文](../../docs-zh/node/README.md)

## Entry points

The following three entry points expose the same `node` subcommands. Examples in this directory use `mcpm node`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm node <command>` |
| `mcpm-server` | `mcpm-server node <command>` |
| `mcpm-tools` | `mcpm-tools node <command>` |

Global options (`--format` / `--tui` / `--console` / `--tsv` / `--json`, `--ssh`, `--ssh-daemon`, `--log-level`, `--remote-logs`) apply to all `node` commands.

## Command overview

### Creation, registration, and inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node new` | Download a Velocity build and initialize a new node workspace | [Create a node](new.md) |
| `node init` | Register an existing local Velocity directory or create a remote workspace | [Registration and inspection](basics.md) |
| `node info` | Inspect node identity, configuration summary, and start command | [Registration and inspection](basics.md#mcpm-node-info) |

### Configuration management

| Document | Contents |
| --- | --- |
| [`node.toml` configuration reference](config.md) | Complete `node.toml` field reference and cluster policy documentation |
| [`mcpm node config`](config-cli.md) | View, read, write, merge, validate, and inspect configuration files from the CLI |

### Launch and attachment

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node launch` | Launch Velocity and its cluster interactively in the foreground or in the background with `-D` | [Launch and attachment](launch.md) |
| `node attach` | Connect to a running Velocity node or cluster | [Launch and attachment](launch.md#mcpm-node-attach) |

### Observability and operations

| Command | Purpose | Documentation |
| --- | --- | --- |
| `node status` | Query a snapshot or continuously monitor node and cluster status with `-d` | [Status monitoring](status.md) |
| `node reload` | Reconcile direct cluster sub-servers at a single tier, sync routes, and reload the proxy | [Cluster reload](reload.md) |
| `node logs` | Inspect a log snapshot or follow live output with `-f` | [Log inspection](logs.md) |
| `node exec` | Execute single or batch console commands non-interactively over stdin | [Command execution](exec.md) |
| `node stop` | Gracefully stop a node (stopping sub-servers per `onStop`) or cancel a pending restart | [Stop, kill, and wait](control.md#mcpm-node-stop) |
| `node kill` | Force-terminate the process immediately or cancel a pending restart | [Stop, kill, and wait](control.md#mcpm-node-kill) |
| `node wait` | Wait until a node reaches `done` or `exited` | [Stop, kill, and wait](control.md#mcpm-node-wait) |

## Top-level auto-routing

The following 11 top-level `mcpm` commands route automatically based on the target workspace type, across local directories, `--ssh` remote paths, and Remote workspaces:

| Top-level command | Behavior on a Velocity node | Explicit node entry point |
| --- | --- | --- |
| `mcpm info` | Display node information | `mcpm node info` |
| `mcpm config` | Manage `node.toml` / `velocity.toml` | `mcpm node config` |
| `mcpm launch` | Launch the node or cluster | `mcpm node launch` |
| `mcpm attach` | Connect to the running node or cluster | `mcpm node attach` |
| `mcpm status` | Query node or cluster status | `mcpm node status` |
| `mcpm reload` | Reload the node and direct cluster sub-servers | `mcpm node reload` |
| `mcpm logs` | View or follow node logs | `mcpm node logs` |
| `mcpm exec` | Execute console commands over stdin | `mcpm node exec` |
| `mcpm stop` | Send `shutdown` for graceful shutdown | `mcpm node stop` |
| `mcpm kill` | Force-terminate the node or cancel a restart | `mcpm node kill` |
| `mcpm wait` | Wait for `done` or `exited` | `mcpm node wait` |

Use `mcpm node new` and `mcpm node init` to create or register Velocity nodes; top-level `mcpm new`, `mcpm init`, `mcpm add-loader`, `mcpm mods`, and `mcpm stash` operate on Minecraft servers.

## Common workflows

### Create and launch interactively

```sh
mcpm node new ./proxy
mcpm node launch ./proxy
```

### Automated scripting

```sh
mcpm node new ./proxy -y
mcpm node launch ./proxy -D -w done
mcpm node status ./proxy
mcpm node exec -s ./proxy "velocity info"
mcpm node logs ./proxy -n 50
mcpm node stop ./proxy -t 60s --kill-on-timeout
```

### Daily cluster operations

```sh
mcpm node launch ./proxy -D -w done     # Start [cluster.servers] sub-servers, sync routes, and launch the proxy
mcpm node status ./proxy                # Inspect root node status and live cluster topology
mcpm node status ./proxy -d             # Open live dynamic monitoring
mcpm node reload ./proxy                # Reconcile direct sub-servers and hot-reload the proxy after editing node.toml
mcpm node stop ./proxy                  # Gracefully stop the proxy and stop managed sub-servers per onStop
```

## Target selection and workspace types

### Target path

When the path argument is omitted, commands operate on the current directory `.`. When `--ssh` is passed explicitly, paths resolve on the remote host. When `--ssh` is omitted and the target is a Remote workspace, the saved SSH connection is reused automatically.

Inside a node directory that configures `[cluster]`, use `@route[/subroute...]` to address a managed sub-server or nested child node by its topology route (for example `mcpm status @lobby`, `mcpm logs @minigames/bed`). For a local directory whose name starts with `@`, pass `./@name`.

| Target argument form | Applicable commands |
| --- | --- |
| Positional `[PATH]` | `node new`, `node init`, `node info`, `node launch`, `node attach`, `node status`, `node reload`, `node logs`, `node stop`, `node kill`, `node wait` |
| `-s`, `--server <PATH>` | `node config`, `node exec` |

### Workspace types

Each mcpm workspace records its type in `.mcpm/mcpm.json`:

| `type` | Local files | Purpose |
| --- | --- | --- |
| `"server"` | `.mcpm/server.json`, `launch.toml`, `conf.toml` | Local Minecraft server |
| `"node"` | `.mcpm/node.json`, `node.toml` | Local Velocity proxy node |
| `"remote"` | `.mcpm/remote.json` | Remote connection stub pointing to a remote Server or Node |
