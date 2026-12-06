# Node operations (`launch`, `attach`, `status`, `logs`, `exec`, `stop`, `kill`, `wait`)

Operational commands for running, inspecting, and automating a managed Velocity proxy node.

Every command on this page works in two equivalent ways:

- **Explicit (`mcpm node <cmd>`)**: strictly requires the target to be a Velocity Node workspace and exposes only Node-compatible options.
- **Auto-routed (`mcpm <cmd>`)**: detects whether the target on the Host is a Minecraft Server or a Velocity Node automatically; passing Minecraft-only options (such as `--auth-jar-policy`, `-A`/`--auth`, `--world`, `-c`/`--communication`, `-w rcon`, `--mirrors`, `--mirror-timeout`, `-r`/`--require-rcon`, or `-u rcon`) against a Velocity Node returns an explicit error.

All operational commands select the target workspace with `-s`, `--server <PATH>` (defaulting to `.`) and support common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` (see [README](../README.md#common-options)).

[简体中文](../../docs-zh/node/operations.md)

---

## `mcpm node launch`

Reads [`node.toml`](config.md), validates Java and launch arguments, starts Velocity as an independent background process, and enters the interactive console by default.

```text
mcpm node launch [OPTIONS]
```

If an instance is already running for that workspace, `launch` returns an error; attach to or stop the active instance first.

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-j`, `--java <EXECUTABLE>` | Override `java.executable` for this launch. |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | Override `jvm.maximumHeap` (and `jvm.initialHeap` when `INITIAL:MAXIMUM` is given). |
| `-G`, `--gc <COLLECTOR>` | Override `jvm.collector` (`serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`). |
| `-p`, `--port <PORT>` | Override `proxy.port` (`1`–`65535`); passes `--port <PORT>` to Velocity without editing `velocity.toml`. |
| `-E`, `--extra <ARGUMENT>` | Append one literal JVM argument after `-O` list operations. |
| `-O`, `--override <KEY=VALUE>` | Override any `node.toml` field (`=` sets a scalar or appends to a list; `+=`/`+` appends; `:=` replaces or clears a list). |
| `-D`, `--detach` | Start in the background, print the run ID, and return without attaching. |
| `-w`, `--wait [done]` | With `-D`, wait until Velocity logs `Done (<time>s)!` before printing the run ID and returning. |
| `--wait-timeout <DURATION>` | Maximum time to wait for `--wait` (for example `30s`, `2m`, `500ms`). Requires `--wait`. |
| `--no-ui` | Use Console/Raw output instead of the Inline TUI. |
| `--input-height <LINES>` | Initial TUI input height (minimum `3`, default `4`). |

### Examples

```sh
mcpm node launch -s ./proxy
mcpm launch -s ./proxy -m 512M:1G -p 25577
mcpm node launch -s ./proxy -D -w done
mcpm --ssh 'ssh user@host' node launch -s /srv/velocity -D -w done
```

### Behavior

- **Transient overrides**: `-j`, `-m`, `-G`, `-p`, `-E`, and `-O` apply to the current launch only and never modify `node.toml` or `velocity.toml`.
- **Command channel**: Velocity proxies always use Java `stdin` (no RCON).
- **Startup progress**: preparation steps (reading `node.toml`, checking Java, starting Java) write to stderr so stdout stays clean. Pressing `Ctrl+C` during preparation cancels before Java spawns.

---

## `mcpm node attach`

Connects to an already running Velocity node to view live logs and status and send console commands interactively.

```text
mcpm node attach [OPTIONS]
```

If the node has exited, `attach` returns an error; start a new instance with `launch`.

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-n`, `--history-lines <LINES>` | Number of recent log lines to replay before live output. Defaults to terminal height (or `24`). Pass `0` to disable replay. |
| `--no-ui` | Use Console/Raw output instead of the Inline TUI. |
| `--input-height <LINES>` | Initial TUI input height (minimum `3`, default `4`). |

### Built-in commands and signals

| Input | Behavior |
| --- | --- |
| `@detach`, `Ctrl+D`, stdin EOF | Disconnect this client while keeping Velocity running. |
| `@stop` | Send `shutdown` to stop Velocity gracefully (or cancel a pending auto-restart). |
| `@kill` | Force-terminate Java immediately (or cancel a pending auto-restart). |
| `@speed` | Toggle compact/full transfer rate display in TUI, or print a one-off snapshot in Console/Raw. |
| `@debug <var> <true\|false>` | Toggle display debug variables. |
| `@@<command>` | Send a built-in command name literally to Velocity stdin. |
| `Ctrl+C` | First press sends `shutdown` (or cancels a pending auto-restart); pressing `Ctrl+C` again while stopping force-kills Java. |

Multiple clients can attach simultaneously; commands execute in order and results triggered by another client are labeled `Executed by another Listener`.

### Command hints (Inline TUI)

In Inline TUI mode, nonblank input shows command completion and syntax hints for:

- **Built-in `@` commands**: `@detach`, `@stop`, `@kill`, `@speed`, and `@debug`.
- **Fixed Velocity console commands** (no leading `/`): `velocity` (`plugins`, `info`, `reload`, `dump`, `heap`), `shutdown [reason]`, `glist [all]`, and `send <player|all> <server>`. Player-only `server` and internal `velocity:callback` are omitted; plugin-added commands can still be typed and sent directly. Typing a leading `/` displays a warning that Velocity does not support `/`, and `Tab` completion automatically strips it.

---

## `mcpm node status`

Read-only inspection of a Velocity node's lifecycle state, process information, proxy port listening check, Java TCP listeners, and active listener count.

```text
mcpm node status [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-H`, `--headers` | Include the header row in Raw output; ignored in Console mode. |

### Examples

```sh
mcpm node status -s ./proxy
mcpm status -s ./proxy --raw --headers
mcpm --ssh 'ssh user@host' node status -s /srv/velocity
```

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

### Raw output

With `--raw` or redirected stdout, prints a single 12-column TSV row (`-H`/`--headers` prepends column names):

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

---

## `mcpm node logs`

Inspect or follow Velocity console output in read-only mode, including retained logs from the most recent exited run.

```text
mcpm node logs [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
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
mcpm node stop [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-W`, `--no-wait` | Return immediately after dispatching `shutdown` without waiting for exit. |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (for example `30s`, `2m`, `1m30s`, `500ms`, or plain seconds `30`). |
| `--kill-on-timeout` | Escalate to force-kill when `--timeout` expires. Requires `-t`. |

- Waits until Java reaches `Exited` by default.
- Idempotent: exits `0` when the node is already stopped or has no managed run.
- `Ctrl+C` stops waiting with exit code `130` without escalating to kill.

---

## `mcpm node kill`

Force-terminates the managed Java process immediately or cancels a pending auto-restart.

```text
mcpm node kill [OPTIONS]
```

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
| `-W`, `--no-wait` | Return immediately after dispatching kill without waiting for final exit. |

Exits `0` idempotently if Java has already exited or there is no managed run.

---

## `mcpm node wait`

Event-driven read-only wait until a Velocity node reaches a target lifecycle state.

```text
mcpm node wait [OPTIONS] -u <done|exited>
```

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered Velocity node directory or Remote workspace. Defaults to `.`. |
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
