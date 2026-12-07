# Stop, kill, and wait

`mcpm stop`, `mcpm kill`, and `mcpm wait` provide non-interactive lifecycle control and event-driven state synchronization alongside `mcpm launch -D`, [`mcpm logs`](logs.md), [`mcpm exec`](exec.md), and [`mcpm status`](status.md).

> **Velocity Node auto-routing**: When `[PATH]` resolves to a Velocity Node workspace on the target Host, `stop` (sends `shutdown`), `kill`, and `wait` automatically route to [Velocity Node operations](../node/operations.md#mcpm-node-stop) (`wait -u rcon` returns an error).

See [README](README.md) for target selection.

## `mcpm stop`

```text
mcpm stop [OPTIONS] [PATH]
```

Sends `stop` to a running server, or cancels a pending auto-restart (`Restarting`).

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-W`, `--no-wait` | Return immediately after dispatching stop without waiting for Java to exit. |
| `-t`, `--timeout <DURATION>` | Maximum time to wait for exit (e.g. `30s`, `2m`, `1m30s`, `500ms`, or plain seconds `30`). |
| `--kill-on-timeout` | Escalate to force-kill when `--timeout` expires. Requires `-t`. |

### Behavior

- Waits until Java reaches `Exited` by default so subsequent file operations (backups, `stash` switches) are safe once the command returns.
- **Idempotent**: exits `0` if the server is already stopped or has no managed run.
- Never force-kills on timeout unless `--kill-on-timeout` is passed explicitly.
- Ctrl+C stops waiting with exit code `130` without escalating to kill.

## `mcpm kill`

```text
mcpm kill [OPTIONS] [PATH]
```

Immediately terminates the managed Java process or cancels a pending auto-restart.

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-W`, `--no-wait` | Return after dispatching kill without waiting for the final exit receipt. |

Exits `0` idempotently when Java has already exited or there is no managed run.

## `mcpm wait`

```text
mcpm wait [OPTIONS] -u <STATE> [PATH]
```

Event-driven read-only wait until the managed server reaches a target state, with no client-side polling.

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-u`, `--until <STATE>` | Target state: `done` (Minecraft startup finished), `rcon` (RCON connected), or `exited`. |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (e.g. `60s`, `2m`). |

### Behavior

- Waiting for `done` or `rcon` fails immediately with the exit reason if Java exits or crashes before reaching the target.
- Waiting for `rcon` fails immediately when RCON is disabled or unavailable for the running server.
- Waiting for `exited` succeeds immediately if no managed run is active.
- Ctrl+C exits the client with code `130` without affecting the server.

## Automation example

```sh
# Launch detached and wait until Done
mcpm launch ./server -D -w done

# Wait for RCON and run a command
mcpm wait ./server -u rcon -t 30s
mcpm exec -s ./server -r "say Server is live"

# Stop gracefully, escalating to kill after 60s
mcpm stop ./server -t 60s --kill-on-timeout
```

## Output modes

- **Console**: prints concise status lines to stdout; idempotent notices and kill-escalation warnings go to stderr.
- **Raw** (`--raw` or redirected stdout): prints a single 4-column TSV line `action\tstate\trun_id\tdetail` to stdout.

| Command | `action` | `state` | Meaning |
| --- | --- | --- | --- |
| `stop` | `already_stopped` | `no_managed_run` or `exited` | Server was already stopped |
| `stop` | `stop_sent` | `stopping` | Stop dispatched (`-W`) |
| `stop` | `cancelled_restart` | `exiting` or `exited` | Pending auto-restart was cancelled |
| `stop` | `stopped` | `exited` | Server exited after stop |
| `stop` | `killed` | `exited` | Escalated to force-kill via `--kill-on-timeout` |
| `kill` | `already_exited` | `no_managed_run` or `exited` | Server had already exited |
| `kill` | `kill_sent` | `killing` | Kill dispatched (`-W`) |
| `kill` | `killed` | `exited` | Server terminated and exit receipt published |
| `wait` | `reached` | `done`, `rcon`, or `exited` | Target state was reached |
