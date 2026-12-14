# Launch and attachment (`launch`, `attach`)

Launch a managed Velocity node (along with `[cluster]` sub-servers) into an interactive console, or connect to a Velocity node or cluster already running in the background.

Commands on this page are also reachable via top-level `mcpm launch` and `mcpm attach` auto-routing.

[简体中文](../../docs-zh/node/launch.md)

---

## `mcpm node launch`

Read [`node.toml`](config.md), launch the Velocity proxy (recursively orchestrating and starting sub-servers when `[cluster]` is configured), and enter the foreground console to inspect live logs, cluster status, and send commands.

```text
mcpm node launch [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-j`, `--java <EXECUTABLE>` | Temporarily override `java.executable` |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | Temporarily override maximum heap (`INITIAL:MAXIMUM` overrides both initial and maximum heap) |
| `-G`, `--gc <COLLECTOR>` | Temporarily override garbage collector (`serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon`) |
| `-p`, `--port <PORT>` | Temporarily override `proxy.port` (`1`–`65535`) |
| `-E`, `--extra <ARGUMENT>` | Append a single JVM argument verbatim after `-O` |
| `-O`, `--override <KEY=VALUE>` | Temporarily override a `node.toml` field (supports `=`, `+=`, `:=`) |
| `-A`, `--auth <API_URL>` | Temporarily override `authlib-injector.apiUrl` |
| `--auth-jar-policy <POLICY>` | Managed auth JAR policy: `auto`, `local`, or `refresh` |
| `--mirrors <MIRROR,...>` | Mirror order for downloading managed `authlib-injector` |
| `--mirror-timeout <CONNECT[:READ]>` | Connect and read timeouts in seconds for managed `authlib-injector` download |
| `--no-cluster` | Skip `[cluster]` sub-server orchestration and start only the current node |
| `--input-height <LINES>` | Initial height of the TUI input area (minimum `3`, default `4`) |

See the [overview](../README.md) for global options.

### Examples

```sh
# Launch a Velocity node (or cluster) and open the interactive console
mcpm node launch ./proxy

# Temporarily override memory and listening port
mcpm launch ./proxy -m 512M:1G -p 25577

# Start only the proxy itself, skipping [cluster] sub-server orchestration
mcpm node launch ./proxy --no-cluster

# Start and focus a specific sub-server from inside a cluster directory
mcpm launch @lobby

# Stream NDJSON events
mcpm node launch ./proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Full-screen console displaying live logs, a dynamic status panel, and a command input area |
| `console` | Redirect default, `--console` | Streaming text log output reading commands from stdin |
| `json` | `--json` / `--format json` | Line-flushed NDJSON event stream |

### Output format

#### TUI

On a terminal, opens a multi-region console ordered top to bottom:

1. **Live log area**: Streams console output for the currently focused node alongside `@` command acknowledgments.
2. **Dynamic status panel**: Displays the focused node's runtime state, listening port, and the `Root:` cluster topology tree (the focused target row is highlighted; press `Option+↑/↓` or `Alt+↑/↓` to cycle across running sub-servers).
3. **Command input area**: Accepts Velocity/Minecraft console commands and built-in `@` directives with live completions and syntax hints.

See [`mcpm node attach` · Built-in commands and shortcuts](#built-in-commands-and-shortcuts) for built-in directives and keybindings.

#### Console

Streams log lines from the focused node (Java `stderr` lines are prefixed with `[java stderr] `) and reads console commands or `@` directives line by line from stdin:

```text
[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...
[12:00:01 INFO]: Listening on /[0:0:0:0:0:0:0:0]:25577
[12:00:01 INFO]: Done (0.52s)!
```

#### JSON

Emits one compact JSON event per line (NDJSON). Schema (see [Status monitoring](status.md#json) and [Stop, kill, and wait](control.md#json) for `StatusOutput`, `Restarting`, and `ExitReason`):

```ts
type AttachEvent =
  | { event: "launch_progress"; message: string; bytes_received: number | null; bytes_total: number | null }
  | { event: "launch_warning"; kind: "jvm_override" | "cluster_auth_overridden"; message: string }
  | { event: "cluster_issue"; parent: string; route: string; target: string | null; message: string }
  | { event: "launch_starting" }
  | { event: "launched"; run_id: string; domain: "node" | "server"; server: string; route: string | null; initial_cursor: number; state: RuntimeState }
  | { event: "focus"; run_id: string; domain: "node" | "server"; server: string; route: string | null; channel: string | null; actual_channel: string; state: RuntimeState }
  | { event: "history_meta"; run_id: string; history_cursor: number; incremental: boolean; omitted_lines: number; gap: { from: number; to: number } | null }
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "log_gap"; from: number; to: number }
  | { event: "state"; run_id: string; channel: string | null; actual_channel: string; state: RuntimeState }
  | { event: "restarting"; run_id: string; previous_exit: ExitReason; rule: string; attempt: number; delay_ms: number; remaining_ms: number }
  | { event: "restart_started"; run_id: string; rule: string; attempt: number; delay_ms: number }
  | { event: "command"; listener_id: string; from_other_listener: boolean; command_id: string; command: string; status: string; channel: string; outcome: string; output: string | null; diagnostic: string | null }
  | { event: "command_gap"; missed: number }
  | { event: "status"; label: string | null; status: StatusOutput }
  | { event: "notice"; source: string; message: string }
  | { event: "error"; source: string; error: { code: string; message: string } }
  | { event: "exit"; run_id: string; domain: "node" | "server"; route: string | null; exit: ExitReason }
  | { event: "detached"; run_id: string; domain: "node" | "server"; route: string | null };

type RuntimeState = {
  state: "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  chunk_progress: number | null;
  rcon_status: string | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
};
```

Examples:

```json
{"event":"launch_starting"}
```

```json
{"event":"launched","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"initial_cursor":0,"state":{"state":"running","stage":"starting","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"focus","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"starting","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"log","seq":0,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

```json
{"event":"state","run_id":"9a1b2c3d","channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"detached","run_id":"9a1b2c3d","domain":"node","route":null}
```

### Notes

- **Temporary override scope**: `-j`, `-m`, `-G`, `-p`, `-E`, `-A`, and `-O` apply to this launch only.
- **Cluster orchestration**: When `[cluster]` is configured and `--no-cluster` is omitted, direct `[cluster.servers]` sub-servers are started as needed (including nested Velocity nodes and shared DAG sub-servers), `velocity.toml` is synchronized, and then the current proxy launches. If an individual sub-server fails, a warning is emitted and the remaining healthy routes continue; run [`mcpm node reload`](reload.md) after fixing the issue.
- **Launching a sub-server by `@route`**: Running `mcpm launch @<route>` from a cluster directory applies the parent node's port and `overrideAuth` policy, synchronizes the parent `velocity.toml`, and opens a console anchored at the cluster `Root` focused on that sub-server.
- **Already-running instances**: When a workspace already has a running instance, connect with `attach` or stop it with `stop` before launching again.

---

## `mcpm node launch -D`

Start a managed Velocity node (and optional `[cluster]` sub-servers) in the background and return to the shell once started, suited for scripts and automation.

```text
mcpm node launch -D [OPTIONS] [PATH]
```

### Options

Accepts all launch configuration options from [`mcpm node launch`](#options), paired with the following background control options:

| Option | Description |
| --- | --- |
| `-D`, `--detach` | Launch in the background and return immediately |
| `-w`, `--wait [done]` | Wait until Velocity prints `Done (<time>s)!` before returning |
| `--wait-timeout <DURATION>` | Maximum time for `--wait` (for example `30s`, `2m`); requires `--wait` |

See the [overview](../README.md) for global options.

### Examples

```sh
# Launch in the background and return immediately
mcpm node launch ./proxy -D

# Launch in the background and wait up to 60s for readiness
mcpm node launch ./proxy -D -w done --wait-timeout 60s

# Launch a cluster in the background and output JSON
mcpm node launch ./proxy -D -w done --json

# Launch in the background on a remote host
mcpm --ssh 'ssh user@host' node launch /srv/velocity -D -w done
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line summary to `stdout`, preparation progress and warnings to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Prints a single-line launch summary to `stdout`:

```text
Launched node · Running · Starting (run 9a1b2c3d)
```

After waiting for readiness with `-w done`:

```text
Launched node · Running · Done · waited for done (run 9a1b2c3d)
```

#### JSON

Schema (see [`mcpm node launch`](#json) for `RuntimeState`):

```ts
type LaunchDetachedOutput = {
  run_id: string;
  domain: "node" | "server";
  server: string;
  route: string | null;
  initial_cursor: number;
  cursor: number;
  waited: "done" | "rcon" | null;
  channel: string | null;
  actual_channel: string | null;
  state: RuntimeState;
  warnings: {
    kind: "jvm_override" | "cluster_auth_overridden";
    message: string;
  }[];
  cluster_issues: {
    parent: string;
    route: string;
    target: string | null;
    message: string;
  }[];
};
```

Example:

```json
{
  "run_id": "9a1b2c3d",
  "domain": "node",
  "server": "/srv/proxy",
  "route": null,
  "initial_cursor": 0,
  "cursor": 320,
  "waited": "done",
  "channel": null,
  "actual_channel": "stdin",
  "state": {
    "state": "running",
    "stage": "done",
    "chunk_progress": null,
    "rcon_status": null,
    "restarting": null,
    "exit": null
  },
  "warnings": [],
  "cluster_issues": []
}
```

### Notes

- **Early exit while waiting**: With `-w done`, if the node exits or crashes before reaching `Done`, the command returns an error immediately with the exit reason.
- **Follow-up operations**: Manage the background node with `mcpm node attach`, `mcpm node status`, `mcpm node logs`, `mcpm node exec`, and `mcpm node stop`.

---

## `mcpm node attach`

Connect to a running Velocity node or cluster to view live logs and cluster status, switch focus across sub-servers, and send console commands interactively.

```text
mcpm node attach [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-n`, `--history-lines <LINES>` | Maximum retained log lines to replay; defaults to terminal height (`24` when unavailable), `0` disables replay |
| `--input-height <LINES>` | Initial height of the TUI input area (minimum `3`, default `4`) |

See the [overview](../README.md) for global options.

### Examples

```sh
# Attach to a running Velocity node or cluster
mcpm node attach ./proxy

# Attach via the cluster root and focus the lobby sub-server directly
mcpm node attach @lobby

# Replay only the last 50 log lines
mcpm attach ./proxy -n 50

# Attach with an NDJSON event stream
mcpm node attach ./proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Full-screen console with live logs, dynamic status panel, and command input area |
| `console` | Redirect default, `--console` | Streaming text log output and stdin command input |
| `json` | `--json` / `--format json` | Line-flushed NDJSON event stream |

### Output format

#### TUI

Matches [`mcpm node launch` · TUI](#tui), displaying live logs, focused node status with the `Root:` cluster topology tree, and the command input box with live completions.

##### Built-in commands and shortcuts

In a cluster console, omitting the target applies to the currently focused node; use `root` or `/` to address the cluster root explicitly:

| Input / Shortcut | Action |
| --- | --- |
| `@detach`, `Ctrl+D`, stdin EOF | Disconnect the client while keeping the server running in the background |
| `@status [target]` | Show live status for the current focus, `root`/`/`, or a named sub-server |
| `@launch <target>` | Start `root`/`/` or a named sub-server in the background (available in cluster mode) |
| `@stop [target]` | Gracefully stop the current focus or target (or cancel a pending restart) |
| `@kill [target]` | Force-terminate the current focus or target immediately (or cancel a pending restart) |
| `@switch <target>` | Switch focus to `root`/`/` or a running sub-server (replaying incremental new logs) |
| `Option+↑/↓` / `Alt+↑/↓` | Cycle focus across running targets in `Root:` topology tree order |
| `@speed` | Toggle rate display in TUI; print a single snapshot in Console mode |
| `@debug <var> <true\|false>` | Toggle a UI debug variable |
| `@@<command>` | Send a console command starting with `@` verbatim |
| `Ctrl+C` | First press sends a graceful stop (or cancels a restart); pressing again while stopping force-kills immediately |

Command completion adapts automatically when switching focus via `@switch`: focusing Velocity suggests proxy commands (`velocity`, `shutdown`, `glist`, `send`), while focusing a Minecraft sub-server switches to Minecraft command suggestions. Target arguments for `@` directives complete dynamically from the live cluster topology.

#### Console

Matches [`mcpm node launch` · Console](#console), streaming log lines and accepting commands from stdin. `@status` renders a status card on a terminal or text summary on `stderr` when redirected.

#### JSON

Uses the same `AttachEvent` NDJSON schema as [`mcpm node launch` · JSON](#json) (without `launch_*` preparation events). Upon attachment, streams `focus`, `history_meta`, and live `log` / `state` / `command` / `status` / `exit` / `detached` events:

```json
{"event":"focus","run_id":"9a1b2c3d","domain":"node","server":"/srv/proxy","route":null,"channel":null,"actual_channel":"stdin","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":null,"restarting":null,"exit":null}}
```

```json
{"event":"history_meta","run_id":"9a1b2c3d","history_cursor":320,"incremental":false,"omitted_lines":0,"gap":null}
```

```json
{"event":"log","seq":280,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

### Notes

- **Focus switching and automatic fallback**:
  - Passing `@route[/subroute...]` opens a cluster-wide console anchored at `Root` with initial focus on that sub-server (pass the sub-server's directory path directly to attach to it standalone).
  - Passing the cluster root path when `Root` has exited but managed sub-servers are still running automatically attaches to the first active sub-server.
  - When the currently focused node exits, its exit details are displayed and focus automatically switches back to `Root` or the next active sub-server until all nodes have exited.
- **Multiple concurrent clients**: Multiple clients can `attach` to the same node simultaneously; command acknowledgments triggered by another client are labeled `Executed by another Listener`.
