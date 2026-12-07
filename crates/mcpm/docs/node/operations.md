# Node operations (`launch`, `attach`, `status`, `reload`, `logs`, `exec`, `stop`, `kill`, `wait`)

Operational commands for running, inspecting, reloading, and automating a managed Velocity proxy node or cluster.

Every command on this page works in two equivalent ways:

- **Explicit (`mcpm node <cmd>`)**: strictly requires the target to be a Velocity Node workspace and exposes only Node-compatible options.
- **Auto-routed (`mcpm <cmd>`)**: detects whether the target on the Host is a Minecraft Server or a Velocity Node automatically; passing Minecraft-only options (such as `--world`, `-c`/`--communication`, `-w rcon`, `-r`/`--require-rcon`, or `-u rcon`) against a Velocity Node returns an explicit error, while Velocity-only commands/flags (`reload`, `--no-cluster`, `--no-graph`, `status -d`/`--dynamic`, `stop -w all`) return an explicit error on a Minecraft Server.

Operational commands select the target workspace with positional `[PATH]` (except `exec`, which uses `-s`, `--server <PATH>`; all default to `.`), support `@route[/subroute...]` static topology cluster child selectors inside a cluster node directory (without requiring ancestor Velocity nodes to be running), and inherit common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` (see [README](../README.md#common-options)).

[简体中文](../../docs-zh/node/operations.md)

---

## `mcpm node launch`

Reads [`node.toml`](config.md), validates Java and launch arguments, starts Velocity as an independent background process, and enters the interactive console by default (displaying a framed dynamic status panel between live logs and the input area in Inline TUI mode).

```text
mcpm node launch [OPTIONS] [PATH]
```

If an instance is already running for that workspace, `launch` returns an error; attach to or stop the active instance first.

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-j`, `--java <EXECUTABLE>` | Override `java.executable` for this launch. |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | Override `jvm.maximumHeap` (and `jvm.initialHeap` when `INITIAL:MAXIMUM` is given). |
| `-G`, `--gc <COLLECTOR>` | Override `jvm.collector` (`serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`). |
| `-p`, `--port <PORT>` | Override `proxy.port` (`1`–`65535`); passes `--port <PORT>` to Velocity without editing `velocity.toml`. |
| `-E`, `--extra <ARGUMENT>` | Append one literal JVM argument after `-O` list operations. |
| `-O`, `--override <KEY=VALUE>` | Override any `node.toml` field (`=` sets a scalar or appends to a list; `+=`/`+` appends; `:=` replaces or clears a list). |
| `-A`, `--auth <API_URL>` | Override `authlib-injector.apiUrl` for this launch. |
| `--auth-jar-policy <POLICY>` | Managed authentication JAR policy (`auto`, `local`, or `refresh`). Requires an enabled `[authlib-injector]` configuration using the managed JAR. |
| `--mirrors <MIRROR1,MIRROR2,...>` | Ordered mirrors/sources for managed `authlib-injector` downloads, comma-separated; replaces Host `backend/download.toml` order when set. |
| `--mirror-timeout <CONNECT[:READ]>` | Positive integer seconds for managed `authlib-injector` downloads (`CONNECT` alone sets `READ` to `3 * CONNECT`). |
| `--no-cluster` | Skip `[cluster]` child orchestration and launch only this Velocity node (rejected on Minecraft Server workspaces). |
| `-D`, `--detach` | Start in the background, print the run ID, and return without attaching. |
| `-w`, `--wait [done]` | With `-D`, wait until Velocity logs `Done (<time>s)!` before printing the run ID and returning. |
| `--wait-timeout <DURATION>` | Maximum time to wait for `--wait` (for example `30s`, `2m`, `500ms`). Requires `--wait`. |
| `--no-ui` | Use Console/Raw output instead of the Inline TUI. |
| `--input-height <LINES>` | Initial TUI input height (minimum `3`, default `4`). |

### Examples

```sh
mcpm node launch ./proxy
mcpm launch ./proxy -m 512M:1G -p 25577
mcpm node launch ./proxy -D -w done
mcpm --ssh 'ssh user@host' node launch /srv/velocity -D -w done
```

### Behavior

- **Transient overrides**: `-j`, `-m`, `-G`, `-p`, `-E`, `-A`, and `-O` apply to the current launch only and never modify `node.toml` or `velocity.toml`.
- **Authentication (`authlib-injector`)**: when `[authlib-injector]` is enabled (in `node.toml` or via `-A`), mcpm checks a manual `jar` or manages `.mcpm/authlib-injector/authlib-injector.jar` according to `--auth-jar-policy` (`auto` repairs missing/corrupt files, `local` forbids downloads, `refresh` downloads latest) and `--mirrors`/`--mirror-timeout`, rejecting duplicate `-javaagent:` or `-Dauthlibinjector.*` options before downloading.
- **Command channel**: Velocity proxies always use Java `stdin` (no RCON).
- **Cluster orchestration**: when `[cluster]` is present in `node.toml` (and `--no-cluster` is not passed), `launch` validates this node first, resolves and starts direct `[cluster.servers]` children recursively (supporting nested Velocity nodes and shared DAG children while intercepting cycles), synchronizes `velocity.toml` and `.mcpm/run/cluster-state.json`, and then launches Velocity. Each started child runs as an independent managed process with its `LaunchOrigin` recorded as `cluster`. If an individual child fails to start, sibling children are not rolled back; a non-fatal cluster warning is printed to stderr and you can fix the child and run `reload`.
- **Launching a child via `@route`**: `mcpm launch @<route>` (or `mcpm node launch @<subnode>` for nested Velocity sub-nodes) applies the parent node's `[cluster]` port policy and syncs its `velocity.toml` (even when the parent Velocity node is stopped; only transitional parent states `Stopping`/`Killing`/`Restarting` are rejected). Unless `-D`/`--detach` is passed, it enters the global cluster `attach` session anchored at `Root` and pre-focused on `@<route>`.
- **Startup progress**: preparation steps (reading `node.toml`, checking Java, orchestrating cluster children, starting Java) write to stderr so stdout stays clean. Pressing `Ctrl+C` during preparation cancels before Java spawns.

---

## `mcpm node attach`

Connects to an already running Velocity node or cluster to view live logs and status, switch active focus across cluster subservers, and send console commands interactively.

```text
mcpm node attach [OPTIONS] [PATH]
```

- Passing `@route[/subroute...]` opens the global cluster `attach` session anchored at `Root` and pre-focused on that child (use a regular path such as `./lobby` to attach standalone to a single server).
- Passing the cluster root path connects to `Root` when open, or falls back to the first open managed child in `Root:` tree order if `Root` has exited; fails only when `Root` and all managed children are closed.
- Whenever the currently monitored server closes (via `Ctrl+C`, `@stop`, `@kill`, crash, or console shutdown), `attach` prints its `Exit` card and automatically falls back to `Root` (if open), then the first open managed child in top-to-bottom DFS order, exiting once all cluster servers have closed.

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-n`, `--history-lines <LINES>` | Maximum recent log lines to replay on connect or focus switch. Defaults to terminal height (or `24`). Pass `0` to disable replay. |
| `--no-ui` | Use Console/Raw output instead of the Inline TUI. |
| `--input-height <LINES>` | Initial TUI input height (minimum `3`, default `4`). |

### Built-in commands and signals

In Velocity cluster sessions, **omitting an optional target always addresses the currently monitored focus**, while `root` or `/` explicitly addresses the cluster root (`root` is reserved in `node.toml` `[cluster.servers]`):

| Input | Behavior |
| --- | --- |
| `@detach`, `Ctrl+D`, stdin EOF | Disconnect this client while keeping servers running in the background. |
| `@status [target]` | Render a framed `Status` card (or Raw TSV on stderr in Raw mode) for the active focus (no arg), `root`/`/`, or a specified subserver. |
| `@launch <target>` | Launch `root`/`/` or a cluster subserver asynchronously in the background using the cluster's port/route policy (Velocity Node sessions only). |
| `@stop [target]` | With no argument, gracefully stop the active focus (or cancel its auto-restart); with `root`/`/` or a subserver, dispatch graceful stop asynchronously to that target. |
| `@kill [target]` | With no argument, force-kill the active focus (or cancel its auto-restart); with `root`/`/` or a subserver, force-kill that target asynchronously. |
| `@switch <target>` | Switch active monitored focus to `root`/`/` or an open subserver (Velocity Node sessions only). Returning to a previously viewed run replays only unseen lines since leaving (capped to `history_lines`), with zero duplicates. |
| `Option+↑/↓` (macOS) / `Alt+↑/↓` (Windows/Linux) | Quick-cycle active focus up/down across open cluster servers in `Root:` tree order in TUI mode (Velocity Node sessions only). |
| `@speed` | Toggle compact/full transfer rate display in TUI, or print a one-off snapshot in Console/Raw. |
| `@debug <var> <true\|false>` | Toggle display debug variables. |
| `@@<command>` | Send a built-in command name literally to the active focus. |
| `Ctrl+C` | First press sends graceful stop to the currently monitored focus (or cancels its pending auto-restart); pressing `Ctrl+C` again while stopping force-kills it. |

Multiple clients can attach simultaneously; commands execute in order and results triggered by another client are labeled `Executed by another Listener`.

In Inline TUI mode, Velocity cluster `attach` displays a **framed dynamic status panel** between live logs and the input area (top-to-bottom order: **Logs → Restart Countdown (if any) → Framed Dynamic Status → Input Box**):

- Expands naturally to fit content up to available terminal height (no artificial half-screen cap; large clusters scroll automatically around the highlighted active row).
- The top detail block follows the currently monitored server, while the `Root:` tree below highlights the entire monitored row across the panel width (and shows a compact single-line `Root` badge on the `Root:` header when monitoring a child).

### Command hints (Inline TUI)

In Inline TUI mode, nonblank input shows command completion and syntax hints for:

- **Built-in `@` commands**: `@detach`, `@status [target]`, `@launch <target>`, `@stop [target]`, `@kill [target]`, `@switch <target>`, `@speed`, and `@debug`, with live dynamic target completion (`root`, `/`, and managed subserver routes) populated from the cluster status snapshot.
- **Host console commands**: hot-swapped automatically on `@switch` — Velocity console hints (`velocity`, `shutdown`, `glist`, `send`, flagging and stripping leading `/`) when focused on a Velocity Node, and Minecraft `help` / `gamerule` hints when focused on a Minecraft Server child.

---

## `mcpm node status`

Read-only inspection of a Velocity node's lifecycle state, process information, proxy port listening check, Java TCP listeners, and active listener count.

```text
mcpm node status [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-d`, `--dynamic` | Continuously poll and display live Velocity / cluster status in an inline TUI (or Console/Raw stream) (Velocity Node only; rejected on Minecraft Server workspaces). |
| `--interval <DURATION>` | Polling delay between completed dynamic status snapshots (default `1s`, minimum `100ms`; requires `-d`/`--dynamic`). |
| `--no-ui` | Use timestamped Console snapshots instead of the inline TUI in `-d`/`--dynamic` mode. |
| `--no-graph` | Skip `[cluster]` topology traversal and show only this Velocity node's single-instance status (rejected on Minecraft Server workspaces). |
| `-H`, `--headers` | Include the header row in Raw output (first frame only in `--dynamic` mode); ignored in Console/TUI. |

### Examples

```sh
mcpm node status ./proxy
mcpm node status ./proxy -d --interval 500ms
mcpm status ./proxy --no-graph
mcpm status ./proxy --raw --headers
mcpm --ssh 'ssh user@host' node status /srv/velocity
```

### Dynamic status mode (`-d`, `--dynamic`)

When `-d`/`--dynamic` is passed, mcpm polls `status.query` with fixed delay `--interval` (default `1s`, minimum `100ms`) after each completed snapshot:

- **TUI mode (default on TTY)**: renders the exact borderless `mcpm status` layout refreshed in-place inside an auto-sized inline viewport (preserving existing terminal scrollback above without switching to the alternate screen, expanding up to full terminal height with scrolling when the `[cluster]` tree overflows) and displays the last refresh timestamp on the header line.
  - `q` / `Esc` / `Ctrl+C`: exit dynamic monitoring while keeping Velocity running in the background (never triggers shutdown).
  - `a`: cleanly tear down the inline viewport and transition directly into interactive cluster `attach` (focusing `Root` when open, or the first open managed child).
  - `r`: refresh status immediately.
  - `Up` / `Down` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End`: scroll the cluster topology tree when taller than the terminal.
- **Console mode (`--no-ui` on TTY)**: prints timestamped Console snapshots separated by a divider line until `Ctrl+C`.
- **Raw mode (`--raw` or piped stdout)**: streams blank-line-separated TSV frames (17-column cluster table or 13-column single-instance row with `--no-graph`), emitting `-H`/`--headers` on the first frame only, and exits cleanly on `Ctrl+C` or broken pipe.

### Managed states and Velocity lifecycle stages

Valid managed states exit with code `0`:

| State | Meaning |
| --- | --- |
| `No managed run` | Registered Velocity node with no managed run record. |
| `Running` | Java process is running (`Starting`, `Done`, `Stopping`, or `Exited`). |
| `Stopping` | Graceful shutdown (`shutdown` / `end` or `stop`) is in progress. |
| `Killing` | Java process is being force-terminated. |
| `Restarting` | Waiting under a `[[restart_on]]` rule before respawning; shows countdown, rule name, attempt count, and previous exit reason. |
| `Exited` | The most recent run ended, with its classified exit reason. |

Velocity lifecycle milestones observed from console logs:

- **`Done`**: matched when Velocity logs `Done (<time>s)!` (integer or decimal seconds, such as `Done (1s)!` or `Done (0.52s)!`).
- **`Stopping`**: matched when Velocity logs `Shutting down the proxy...`.

### Planned proxy port and TCP listener observation

When Java is running, mcpm determines the planned proxy port in this precedence order:

1. **Launch arguments (`argument`)**: `proxy.port` in `node.toml` (or `-p` / `-O` launch overrides) and `proxy.extraArguments` are scanned together. Duplicate `-p` / `--port` flags, malformed port values, or unrecognized extra proxy options fail closed to `unknown` (`port_source` empty), matching Velocity's `joptsimple` CLI parser behavior.
2. **Native proxy config (`velocity.toml`)**: `bind` port parsed from `<workingDirectory>/velocity.toml` when no argument port is specified. On a new node's first boot (when `velocity.toml` does not exist yet at startup and no argument port was specified), subsequent `mcpm status` / `mcpm node status` calls automatically pick up the `bind` port (`velocity.toml`) and check TCP listening once Velocity creates `velocity.toml`; duplicate `-p`/`--port` or unrecognized extra options still fail closed to `unknown`.

mcpm compares the planned port against TCP listening sockets owned by the managed Java process tree on the target Host and also reports all TCP listen addresses owned by Java (`java_listen`).

### Raw output (single-instance mode)

When `[cluster]` is not configured or `--no-graph` is passed, `--raw` or redirected stdout prints a single 13-column TSV row (`-H`/`--headers` prepends column names):

| Column | Name | Values and description |
| --- | --- | --- |
| 1 | `state` | `no_managed_run`, `running`, `stopping`, `killing`, `restarting`, or `exited` |
| 2 | `proxy_status` | `starting`, `done`, `stopping`, `exited`, or empty |
| 3 | `run_id` | Managed run ID |
| 4 | `pid` | Current Java PID |
| 5 | `uptime_ms` | Current Java process uptime in milliseconds |
| 6 | `planned_port` | Planned proxy port (`1`–`65535`) |
| 7 | `port_source` | `argument`, `velocity.toml`, or empty |
| 8 | `proxy_listen` | Comma-separated Java TCP listen addresses matching `planned_port` |
| 9 | `java_listen` | Comma-separated TCP listen addresses owned by the Java process tree |
| 10 | `listeners` | Active command-result subscriber count |
| 11 | `exit_kind` | `exit`, `crash`, `killed_by_kacco`, `killed_by_user`, or empty |
| 12 | `exit_detail` | `EXITED(0)`, `CRASHED(<code>)`, `KilledByKacco(<signal>)` / `KilledByKacco`, `KilledByUser`, or for `restarting`: `previous_exit=<...>;rule=<rule>;attempt=<attempt>;delay_ms=<delay_ms>;remaining_ms=<remaining_ms>` |
| 13 | `origin` | `direct` or `cluster:<route>@<parent_path>#<parent_run_id>` (empty when `no_managed_run`) |

### Cluster topology mode

When `[cluster]` is configured in `node.toml` and `--no-graph` is omitted, `status` performs an on-demand read-only DFS traversal of the cluster:

- **Console mode**: renders the root Velocity node block followed by a `Root:` tree showing each route's loader badge, lifecycle state/stage, planned or routed address, port policy (`(inherit)`, `(auto)`, or `(<port>)`), and diagnostic tags:
  - `[owned]` / `[keep]` / `[always]`: effective `onStop` policy for managed children.
  - `[shared]` / `[shared ↑]`: first expanded vs folded duplicate occurrence of a shared DAG target.
  - `[drift: <detail>]`: child's live planned address diverges from the parent's `velocity.toml` route.
  - `[cycle]`: target is already an ancestor on the active DFS path.
  - `[offline]`: managed child is not currently running.
  - `[error: <detail>]`: workspace path or metadata could not be inspected.
- **Raw mode (`--raw [-H]`)**: emits a unified 17-column TSV where **row 1 is always the root Velocity node** (`parent_path` and `route` empty) and subsequent rows follow DFS traversal order:

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
```

`flag` takes one of `ok`, `shared`, `cycle`, `drift`, `offline`, or `error`.

---

## `mcpm node reload`

Single-layer Velocity proxy and cluster reconciliation (`mcpm reload` or `mcpm node reload`). Strictly requires a Velocity Node workspace; targeting a Minecraft Server returns a domain-mismatch error.

```text
mcpm node reload [OPTIONS] [PATH]
mcpm reload [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `--no-start` | Reuse already-running `[cluster.servers]` children without starting stopped ones. |

### Examples

```sh
mcpm node reload ./proxy
mcpm reload ./proxy --no-start
```

### Behavior

- **Standalone node (no `[cluster]`)**: requires Velocity to be running and sends `velocity reload` over `stdin`.
- **Cluster node (`[cluster]` configured)**: reconciles **direct** `[cluster.servers]` children only (never cascades `reload` to child Velocity nodes), updates `velocity.toml` and `.mcpm/run/cluster-state.json` (routes removed from `node.toml` are dropped from shutdown tracking), and sends `velocity reload` if the proxy is currently running. Non-fatal child issues write to stderr without aborting healthy sibling routes.
- **Raw output**: deterministic 8-column TSV on stdout (`mode`, `proxy_reloaded`, `route`, `action`, `address`, `target`, `domain`, `run_id`), where `mode` is `single` or `cluster` and `action` is `reloaded`, `synced`, `started`, `reused`, `skipped`, `external`, or `failed`. Non-fatal issues always go to stderr.

---

## `mcpm node logs`

Inspect or follow Velocity console output in read-only mode, including retained logs from the most recent exited run.

```text
mcpm node logs [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-n`, `--lines <LINES>` | Trailing logical lines to print (default `100` when `--all` and `--since-cursor` are omitted). |
| `-a`, `--all` | Print all retained log output (up to 1 MiB stdout and 1 MiB stderr). |
| `-f`, `--follow` | Follow live output until Java exits or `Ctrl+C` is pressed (exits with code `130` without affecting Velocity). |
| `--source <SOURCE>` | Filter stream: `all` (default), `stdout`, or `stderr`. |
| `--since-cursor <SEQ>` | Print only bytes at or after monotonic byte cursor `SEQ`. |
| `--print-cursor` | Print final cursor and run ID to stderr after finishing. |

`-n`, `-a`, and `--since-cursor` are mutually exclusive. Console mode colors recognized Velocity log headers and prefixes stderr lines with `[java stderr] `; Raw mode writes raw bytes to stdout and emits `cursor=<SEQ>\trun_id=<ID>` on stderr when `--print-cursor` is set.

---

## `mcpm node exec`

Send Velocity console commands non-interactively over Java `stdin`.

```text
mcpm node exec [OPTIONS] [--] <COMMAND...>
mcpm node exec [OPTIONS] -i
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-i`, `--stdin` | Read one command per non-blank line from stdin and execute serially, stopping on first failure. Conflicts with positional command and `--command-id`. |
| `-f`, `--force` | Send even when the node has not reached `Done`. Exited nodes are still rejected. |
| `--command-id <ID>` | Explicit idempotency key for single-command execution (1–128 bytes). |

### Examples

```sh
mcpm node exec -s ./proxy "velocity info"
mcpm exec -s ./proxy "velocity plugins"
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i
```

### Behavior

- **Readiness guard**: requires `Running · Done` by default; pass `-f` to override.
- **Literal commands**: does not interpret `attach` built-ins such as `@stop` or `@kill`. Commands must be a single line up to 16 KiB without newlines or NUL bytes.
- **Delivery and output**: commands are delivered to Velocity's `stdin`; command responses appear in the node's stdout logs (inspect with `logs` or `attach`). On success, `exec` prints a delivery notice to stderr, keeps stdout empty, and exits `0`.

---

## `mcpm node stop`

Sends `shutdown` to stop a running Velocity proxy gracefully, or cancels a pending auto-restart.

```text
mcpm node stop [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-w`, `--wait <MODE>` | Wait mode: `all` (default; wait for Velocity and all cluster subnodes stopped by `onStop` policies), `self` (wait only for this Velocity node), or `none` (return immediately after dispatching `shutdown`). |
| `-W`, `--no-wait` | Shorthand for `--wait none`: return immediately after dispatching `shutdown` without waiting for exit. Conflicts with `-w`, `-t`, and `--kill-on-timeout`. |
| `-t`, `--timeout <DURATION>` | Maximum total wait duration (for example `30s`, `2m`, `1m30s`, `500ms`, or plain seconds `30`). Conflicts with `-W` and `-w none`. |
| `--kill-on-timeout` | Escalate remaining unexited targets to force-kill when `--timeout` expires. Requires `-t`. |

### Examples

```sh
mcpm node stop ./proxy
mcpm stop ./proxy -w self
mcpm node stop ./proxy -t 60s --kill-on-timeout
```

### Behavior

- **Live wait progress and detach**: terminal stderr displays the servers currently waiting to exit and clears automatically on completion, leaving a concise summary line on stdout without per-subnode exit listings. Pressing `Ctrl+C` detaches from waiting with exit code `130` while shutdown continues in the background, without escalating to kill.
- **Idempotency and resumption**: exits `0` when the node (and, in `all` mode, its cascaded subnodes) is already stopped or has no managed run; if Velocity has already exited while cascaded subnodes are still stopping, running `stop -w all` resumes waiting for the remaining subnodes.
- **Cluster child shutdown**: when a Velocity node with `[cluster]` stops gracefully (or cancels a pending auto-restart), it applies the recorded `onStop` policy for each direct managed child (`keep` leaves running, `owned` stops only children spawned by this Velocity run, `always` stops running children regardless of origin). `[[restart_on]]` respawns do not stop children.
- **Timeout reporting**: exceeding `--timeout` without `--kill-on-timeout` fails and lists every server that has not exited on stderr; with `--kill-on-timeout`, timed-out targets are listed on stderr and escalated to force-kill (if the root Velocity node itself is force-killed on timeout, child servers are not stopped).

---

## `mcpm node kill`

Force-terminates the managed Java process immediately or cancels a pending auto-restart.

```text
mcpm node kill [OPTIONS] [PATH]
```

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-W`, `--no-wait` | Return immediately after dispatching kill without waiting for final exit. |

Exits `0` idempotently if Java has already exited or there is no managed run. Force-killing a Velocity proxy never stops its `[cluster]` child servers.

---

## `mcpm node wait`

Event-driven read-only wait until a Velocity node reaches a target lifecycle state.

```text
mcpm node wait [OPTIONS] -u <done|exited> [PATH]
```

| Option | Description |
| --- | --- |
| `[PATH]` | Registered Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-u`, `--until <STATE>` | Target state: `done` (Velocity logged `Done (<time>s)!`) or `exited`. |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (for example `60s`, `2m`). |

- Waiting for `done` fails immediately with the exit reason if Java exits or crashes first.
- Waiting for `exited` succeeds immediately when no managed run is active.
- `Ctrl+C` exits the client with code `130` without affecting Velocity.

### Shared Raw output for `stop`, `kill`, and `wait`

In Raw mode (`--raw` or redirected stdout), `stop`, `kill`, and `wait` print the same 4-column TSV format as the top-level server control commands:

```text
action	state	run_id	detail
```

See [Stop, kill, and wait](../server/control.md#output-modes) for the full `action` / `state` value table.
