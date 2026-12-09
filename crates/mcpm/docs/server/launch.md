# Launch and attach (`launch`, `attach`)

Launch a managed Minecraft server into an interactive console, start it in the background with `-D`, or attach to a running server to view live logs and enter commands interactively.

Running `mcpm launch` or `mcpm attach` against a Velocity node workspace automatically routes to [Velocity node launch and attach](../node/launch.md#mcpm-node-launch).

[简体中文](../../docs-zh/server/launch.md)

---

## `mcpm launch`

Read `launch.toml` and `conf.toml` to start a managed Java server and open the foreground interactive console to view live logs, runtime status, and enter Minecraft console commands.

```text
mcpm launch [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-j`, `--java <EXECUTABLE>` | Temporarily override `java.executable` |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | Temporarily override maximum heap size (`INITIAL:MAXIMUM` overrides initial heap as well) |
| `-G`, `--gc <COLLECTOR>` | Temporarily override garbage collector (`serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon`) |
| `-p`, `--port <PORT>` | Temporarily override `server.port` (`1`–`65535`) |
| `--world <DIRECTORY>` | Temporarily override `server.world` |
| `-E`, `--extra <ARGUMENT>` | Append a verbatim JVM argument after `-O` overrides |
| `-O`, `--override <KEY=VALUE>` | Temporarily override a `conf.toml` field (supports `=`, `+=`, `:=`) |
| `-A`, `--auth <API_URL>` | Temporarily override `authlib-injector.apiUrl` |
| `--auth-jar-policy <POLICY>` | Managed auth JAR policy: `auto` (default), `local`, or `refresh` |
| `--mirrors <MIRROR,...>` | Mirror order for downloading managed `authlib-injector` |
| `--mirror-timeout <CONNECT[:READ]>` | Connection and read timeouts (seconds) for managed `authlib-injector` downloads |
| `-c`, `--communication <MODE>` | Command channel policy: `auto` (default, prefers RCON), `rcon`, or `stdin` |
| `--no-cluster` | Skip `[cluster]` child orchestration (Velocity nodes only) |
| `--input-height <LINES>` | Initial height of the TUI command input area (minimum `3`, default `4`) |

See [Overview](../README.md) for global options.

### Examples

```sh
# Launch the server and open the interactive console
mcpm launch ./server

# Temporarily override Java, heap memory, GC, and listen port
mcpm launch ./server -j /opt/jdk/bin/java -m 1G:4G -G g1 -p 25566

# Append a JVM argument or override a config field with -O
mcpm launch ./server -E '-Dfile.encoding=UTF-8' -Ojvm.threadStack=2M

# Launch with the RCON command channel policy
mcpm launch ./server --communication rcon

# Output NDJSON event stream
mcpm launch ./server --json

# Launch a remote server
mcpm --ssh 'ssh user@host' launch /srv/minecraft
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Full-screen console displaying live logs, status bar, and command input with completion |
| `console` | Redirect default, `--console` | Streaming text log output accepting commands line by line from standard input |
| `json` | `--json` / `--format json` | Line-flushed NDJSON event stream |

### Output format

#### TUI

In a terminal, opens a multi-region interactive console arranged from top to bottom:

1. **Live log area**: Continuously scrolls server `stdout` and `stderr` output, RCON command receipts, and `@` built-in command results.
2. **Bottom status bar**: Displays Java lifecycle state, server runtime stage, command channel, and communication status (showing live throughput below it when `@speed` is enabled).
3. **Command input area**: Supports Minecraft command and `/gamerule` completion hints (up to 5 suggestions, `Tab` to complete, `Enter` to submit, `↑`/`↓` on an empty input box to browse command history).

See [`mcpm attach` · Built-in commands and shortcuts](#built-in-commands-and-shortcuts) for built-in commands and keybindings.

#### Console

Streams server log lines (Java `stderr` lines carry a `[java stderr] ` prefix) and accepts server commands or `@` built-in commands line by line from standard input:

```text
[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4
[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type "help"
```

#### JSON

Emits one compact JSON event per line (NDJSON). Schema definition (see [Status query](status.md#json) and [Stop, kill, and wait](control.md#json) for `StatusOutput`, `ExitReason`, and `Restarting`):

```ts
type AttachEvent =
  | { event: "launch_progress"; message: string; bytes_received: number | null; bytes_total: number | null }
  | { event: "launch_warning"; kind: "jvm_override" | "cluster_auth_overridden"; message: string }
  | { event: "cluster_issue"; parent: string; route: string; target: string | null; message: string }
  | { event: "launch_starting" }
  | { event: "launched"; run_id: string; domain: "server" | "node"; server: string; route: string | null; initial_cursor: number; state: RuntimeState }
  | { event: "focus"; run_id: string; domain: "server" | "node"; server: string; route: string | null; channel: string | null; actual_channel: string; state: RuntimeState }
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
  | { event: "error"; source: string; error: ErrorDetail }
  | { event: "exit"; run_id: string; domain: "server" | "node"; route: string | null; exit: ExitReason }
  | { event: "detached"; run_id: string; domain: "server" | "node"; route: string | null };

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
{"event":"launched","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"initial_cursor":0,"state":{"state":"running","stage":"starting_or_unknown","chunk_progress":null,"rcon_status":"unknown","restarting":null,"exit":null}}
```

```json
{"event":"focus","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"channel":"auto","actual_channel":"rcon","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":"connected","restarting":null,"exit":null}}
```

```json
{"event":"log","seq":0,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

```json
{"event":"detached","run_id":"8f3c1e2a","domain":"server","route":null}
```

### Notes

- **Configuration files**: Requires `launch.toml`, `conf.toml`, and `.mcpm/server.json`. Minimal example:

```toml
# launch.toml
[entry]
type = "jar"
path = "server.jar"
```

```toml
# conf.toml
[java]
executable = "java"

[jvm.heap]
initial = "1G"
maximum = "4G"

[server]
nogui = true
```

- **Temporary overrides and argument order**: Shortcut flags and `-O` apply to the current launch only without modifying `conf.toml`. `-Okey=value` sets a scalar or appends to a list, `-Okey+=value` appends to a list, and `-Okey:=value` replaces a list (omitting the value clears it). Specify each scalar field once per launch. JVM arguments are assembled in order from `jvm.extraArguments` in `launch.toml`, structured `[jvm]` fields in `conf.toml`, `jvm.extraArguments` in `conf.toml` (including `-E`), and `[authlib-injector]`; if extra arguments duplicate structured fields, a warning is printed to `stderr` and launch continues.
- **authlib-injector authentication**: Enabled by setting `[authlib-injector] apiUrl` in `conf.toml` or passing `-A <API_URL>`. When `jar` is omitted, mcpm manages the JAR according to `--auth-jar-policy` (`auto` reuses a valid local file or downloads one, `local` uses a local file only, `refresh` downloads the latest release). When `jar` is set explicitly, that server-relative file path is used directly.
- **Command channels and RCON**: `auto` (default) and `rcon` prefer RCON from `server.properties` (falling back to stdin if connection or authentication is unavailable); `stdin` uses Java standard input only. RCON returns complete synchronous output, while stdin responses appear in the log stream.
- **Single-instance rule**: One managed instance runs per server directory at a time; use `attach` to connect to a running instance or `stop` before launching again.

---

## `mcpm launch -D`

Start a managed Minecraft server in the background, output a launch receipt (optionally waiting for readiness), and return to the shell immediately for scripts and automation.

```text
mcpm launch -D [OPTIONS] [PATH]
```

### Options

Supports all launch override, authentication, mirror, and channel options from [`mcpm launch`](#options), plus the following background control options:

| Option | Description |
| --- | --- |
| `-D`, `--detach` | Launch in the background and return directly |
| `-w`, `--wait [STATE]` | Wait until the server reaches `done` (default) or `rcon` before returning |
| `--wait-timeout <DURATION>` | Maximum duration for `--wait` (such as `30s`, `2m`); requires `--wait` |

See [Overview](../README.md) for global options.

### Examples

```sh
# Launch in the background and return immediately
mcpm launch ./server -D

# Launch in the background and wait for Minecraft to finish loading (up to 2 minutes)
mcpm launch ./server -D -w done --wait-timeout 2m

# Launch in the background, wait for RCON readiness, and output JSON
mcpm launch ./server -D -w rcon --json

# Launch in the background on a remote host
mcpm --ssh 'ssh user@host' launch /srv/minecraft -D -w done
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line launch receipt on `stdout`, and preparation progress and warnings on `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

`stdout` prints a single-line launch summary:

```text
Launched server · Running · Starting (run 8f3c1e2a)
```

With `-w done` after readiness is reached:

```text
Launched server · Running · Done · waited for done (run 8f3c1e2a)
```

#### JSON

Schema definition (see [`mcpm launch`](#json) for `RuntimeState`):

```ts
type LaunchDetachedOutput = {
  run_id: string;
  domain: "server" | "node";
  server: string;
  route: string | null;
  initial_cursor: number;
  cursor: number;
  waited: "done" | "rcon" | null;
  channel: "auto" | "rcon" | "stdin" | null;
  actual_channel: "rcon" | "stdin" | null;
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
  "run_id": "8f3c1e2a",
  "domain": "server",
  "server": "/srv/mc/survival",
  "route": null,
  "initial_cursor": 0,
  "cursor": 14820,
  "waited": "done",
  "channel": "auto",
  "actual_channel": "rcon",
  "state": {
    "state": "running",
    "stage": "done",
    "chunk_progress": null,
    "rcon_status": "connected",
    "restarting": null,
    "exit": null
  },
  "warnings": [],
  "cluster_issues": []
}
```

### Notes

- **Early exit while waiting**: With `-w done` or `-w rcon`, if the process exits or crashes before reaching the target state, the command returns an error immediately with the exit reason.
- **Subsequent operations**: After a background launch, manage the instance with `mcpm attach`, `mcpm status`, `mcpm logs`, `mcpm exec`, and `mcpm stop`.

---

## `mcpm attach`

Connect to a running Minecraft server, replay recent log history, stream live output, inspect status, and send commands interactively.

```text
mcpm attach [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-n`, `--history-lines <LINES>` | Maximum number of historical log lines to replay; defaults to terminal height (`24` if unavailable), `0` for live output only |
| `--input-height <LINES>` | Initial height of the TUI command input area (minimum `3`, default `4`) |

See [Overview](../README.md) for global options.

### Examples

```sh
# Attach to a running server
mcpm attach ./server

# Replay the last 100 log lines and set the input area height
mcpm attach ./server --history-lines 100 --input-height 5

# Attach with an NDJSON event stream
mcpm attach ./server --json

# Attach to a running remote server
mcpm --ssh 'ssh user@host' attach /srv/minecraft
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Full-screen console with live logs, status bar, and command input with completion |
| `console` | Redirect default, `--console` | Streaming text log output and standard input command execution |
| `json` | `--json` / `--format json` | Line-flushed NDJSON event stream |

### Output format

#### TUI

Matches [`mcpm launch` · TUI](#tui), opening the interactive console and replaying the most recent screen of historical logs (separated from live output by a `History` marker).

##### Built-in commands and shortcuts

| Input / Shortcut | Behavior |
| --- | --- |
| `@detach`, `Ctrl+D`, stdin EOF | Detach the current client while the server keeps running in the background |
| `@status` | Display the current live status summary |
| `@stop` | Send a graceful stop command (or cancel a pending auto-restart) |
| `@kill` | Force-terminate the Java process immediately (or cancel a pending auto-restart) |
| `@speed` | Toggle throughput display (compact/full) in TUI; print a single snapshot in Console |
| `@@<command>` | Send a console command starting with `@` verbatim (for example, `@@stop`) |
| `Ctrl+C` | First press requests graceful shutdown; pressing again while stopping force-kills immediately |

Once connected over RCON, server `help` completion candidates load automatically; if loading fails, `Failed to fetch help` is shown.

#### Console

Matches [`mcpm launch` · Console](#console), streaming sanitized log lines and reading commands from standard input; when redirected, `@status`, command receipts, and exit reports are written to `stderr`.

#### JSON

Uses the same `AttachEvent` NDJSON schema as [`mcpm launch` · JSON](#json) (without `launch_*` preparation events), emitting `focus`, `history_meta`, and live `log`, `state`, `command`, `status`, `exit`, and `detached` events:

```json
{"event":"focus","run_id":"8f3c1e2a","domain":"server","server":"/srv/mc/survival","route":null,"channel":"auto","actual_channel":"rcon","state":{"state":"running","stage":"done","chunk_progress":null,"rcon_status":"connected","restarting":null,"exit":null}}
```

```json
{"event":"history_meta","run_id":"8f3c1e2a","history_cursor":14820,"incremental":false,"omitted_lines":0,"gap":null}
```

```json
{"event":"log","seq":14700,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

### Notes

- **Multiple concurrent clients**: Multiple clients can `attach` to the same server simultaneously; commands execute sequentially, and receipts triggered by another client are labeled `Executed by another Listener`. Newly attached clients receive command receipts generated after connection.
- **Detach completion**: Running `@detach` or disconnecting waits for receipts of already-submitted commands to finish printing before exiting.
- **Exited instances**: Attaching to an exited instance returns an error; inspect retained logs with [`mcpm logs`](logs.md) or restart with `mcpm launch`.
