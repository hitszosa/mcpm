# Server status

`mcpm status` inspects a server's current managed run state, including its lifecycle, Java process, port listeners, RCON status, and active listener count. It is read-only and suited for routine checks after detached launches, diagnostics, and scripts.

> **Velocity Node auto-routing**: When `[PATH]` resolves to a Velocity Node workspace on the target Host, `mcpm status` automatically routes to [Velocity Node status](../node/operations.md#mcpm-node-status) (showing proxy port and Java listeners without RCON or crash-report fields, plus the live `[cluster]` topology graph when configured, and supporting `-d`/`--dynamic` live monitoring). `--no-graph`, `-d`/`--dynamic`, `--interval`, and `--no-ui` are Velocity Node only (`--no-graph` and `-d`/`--dynamic` are rejected on Minecraft Server workspaces).

See [README](README.md) for target selection.

## Usage

```text
mcpm status [OPTIONS] [PATH]
```

## Options

| Option | Description |
| --- | --- |
| `[PATH]` | Server directory, registered Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-d`, `--dynamic` | Continuously poll and render live Velocity status in a half-screen inline TUI (or Console/Raw stream) (Velocity Node only; rejected on Minecraft Server workspaces). |
| `--interval <DURATION>` | Polling delay between completed dynamic status snapshots (default `1s`, minimum `100ms`; requires `-d`/`--dynamic`). |
| `--no-ui` | Use timestamped Console snapshots instead of the half-screen inline TUI in `-d`/`--dynamic` mode. |
| `--no-graph` | Skip `[cluster]` topology traversal and show only the root Velocity node (Velocity Node only; rejected on Minecraft Server workspaces). |
| `-H`, `--headers` | Include column names in Raw output (first frame only in `--dynamic` mode); ignored in Console/TUI. |

Common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` are described in [README](../README.md#common-options).

## Examples

```sh
mcpm status ./server
mcpm status ./server --raw --headers
mcpm status ./workspace
mcpm --ssh 'ssh user@host' status /srv/minecraft
```

## States and exit codes

The command reports one of six valid managed states and exits with code `0`:

| State | Meaning |
| --- | --- |
| `No managed run` | Registered server directory with no managed run record. |
| `Running` | The Java process is running. |
| `Stopping` | The server is shutting down. |
| `Killing` | The Java process is being force-stopped. |
| `Restarting` | Waiting to restart under the restart policy, with remaining time, rule name, attempt count, and previous exit reason. |
| `Exited` | The most recent managed run has ended, with its exit reason. |

Exit reasons fall into four categories:

- `Clean exit (exit code 0)`: normal exit.
- `Crashed (exit code N)`: nonzero exit.
- `Killed by MCPM (exit code N)`: force-stopped by mcpm.
- `Killed externally`: terminated by an external signal or action.

Invalid or unregistered directories, SSH failures, corrupted run records, or an unreachable running instance return an error and exit with a nonzero status.

## Console output

Console output is used when stdout is a terminal and `--raw` is omitted. `NO_COLOR` disables colors:

```text
Running · Done
Server:    /srv/mc/survival
Run ID:    8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123
Origin:    direct
Process:   PID 48210 · up 2h 14m 35s
Game port: 25565 (properties) · listening 0.0.0.0:25565, [::]:25565
RCON:      localhost:25575 (default) · listening 127.0.0.1:25575 · connected
Channel:   rcon (policy: auto)
Listeners: 2
```

Fields are shown according to the current state:

- **Header line**: managed state. `Running` and `Stopping` include the Minecraft stage (`Starting or unknown`, `Generating chunks (N%)`, `Done`, `Stopping`, or `Exited`); `Restarting` includes the countdown and previous exit reason; `Exited` includes the exit reason.
- **Server**: canonical server path on the target host, with the remote destination appended when queried through a Remote workspace.
- **Run ID**: managed run identifier, omitted when there is no managed run.
- **Origin**: how the run was started (`direct` or `cluster · <route> (<parent>)`), omitted when there is no managed run and preserved across automatic restarts.
- **Process**: current Java PID and uptime. Shown while Java is alive and reset on automatic restart.
- **Game port**: planned game port, its source, and matching TCP listen addresses owned by the Java process. Shown while Java is alive.
- **RCON**: RCON configuration state, listen addresses, and connection state (`connected`, `unknown`, `unavailable`). Shown while Java is alive.
- **Channel**: active command channel and configured policy. Shown while the managed run is active.
- **Listeners**: count of ready command-result subscribers (such as active `launch` or `attach` clients). Preserved while waiting for an automatic restart.

## Ports, RCON, and listeners

### Planned game port

The planned game port is resolved in this order:

1. **Launch arguments (`argument`)**: `server.port` in `conf.toml`, launch overrides such as `-p` or `-O`, or an explicit `--port` in extra arguments.
2. **Server properties (`properties`)**: `server-port` in `<Java working directory>/server.properties`, used when no argument port is specified and argument boundaries are known. On a first boot where `server.properties` did not exist at startup, subsequent `status` calls automatically pick up `server-port` once the server writes the file.

A port of `0`, an invalid or missing value, or unrecognized options in extra arguments result in `unknown`.

### RCON configuration

RCON settings are read from `server.properties` in the Java working directory (`process.workingDirectory` in `launch.toml`, defaulting to the server root) each time Java starts or automatically restarts:

- Missing file or disabled setting shows `disabled`.
- Malformed file or invalid field values show `invalid`.
- Valid configuration shows `<host>:<port>`, with `(default)` when `rcon.port` is omitted and defaults to `25575`.

Edits to `server.properties` made while Java is running take effect on the next start or automatic restart.

### TCP listener observation

When queried, mcpm reads OS TCP listening sockets owned by the current managed Java process tree on the target host and matches them against the planned game port and the configured RCON endpoint:

- **Matching sockets found**: shows `listening <addresses>`.
- **No matching sockets**: shows `not listening`.
- **Other Java listeners**: when the planned game port is `unknown`, or no socket matches the planned port while Java listens on other TCP ports, Console also shows `java listening <addresses>`.
- **Observation unavailable**: when OS socket inspection is unavailable or RCON host resolution fails, the listener state shows `listen unknown`.

Status queries inspect OS sockets on the target host without opening an RCON connection.

## Raw output

With `--raw` or redirected stdout, the command outputs a single 15-column TSV row. `--headers` adds the header row first.

Backslashes, tabs, and newlines are escaped. IPv6 addresses use brackets. Multiple listen addresses are sorted and comma-separated. Unknown or inapplicable fields are empty.

| Column | Name | Values and description |
| --- | --- | --- |
| 1 | `state` | `no_managed_run`, `running`, `stopping`, `killing`, `restarting`, or `exited` |
| 2 | `minecraft_state` | `generating_chunks`, `done`, `stopping`, `exited`, or empty |
| 3 | `server` | Canonical server path on the target host |
| 4 | `run_id` | Managed run ID |
| 5 | `pid` | Current Java PID |
| 6 | `uptime_ms` | Current Java process uptime in milliseconds |
| 7 | `planned_game_port` | Planned game port (`1`–`65535`) |
| 8 | `planned_game_port_source` | `argument` or `properties` |
| 9 | `game_listen` | Comma-separated Java TCP listen addresses matching `planned_game_port` |
| 10 | `rcon_endpoint` | Configured RCON endpoint (`<host>:<port>`) |
| 11 | `rcon_listen` | Comma-separated Java TCP listen addresses matching `rcon_endpoint` |
| 12 | `rcon_status` | `connected`, `unavailable`, or empty |
| 13 | `listeners` | Active command-result subscriber count |
| 14 | `detail` | Structured extra detail; see below |
| 15 | `origin` | Launch origin: `direct`, `cluster:<route>@<parent>[#<parent_run_id>]`, or empty when `no_managed_run` |

`detail` column format:

| Condition | Format |
| --- | --- |
| Generating chunks | `progress=<percent>%` |
| Waiting to restart | `previous_exit=<reason>;rule=<rule>;attempt=<count>;delay_ms=<delay>;remaining_ms=<remaining>` |
| Run exited | `exited`, `crashed;code=<code>`, `killed_by_kacco;code=<code>`, or `killed_by_user` |
| Other states | Empty |
