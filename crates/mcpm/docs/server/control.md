# Stop, kill, and wait (`stop`, `kill`, `wait`)

Perform graceful shutdown, forced termination, and event-driven state waits on a managed Minecraft server, designed to pair with `mcpm launch -D`, [`mcpm status`](status.md), [`mcpm logs`](logs.md), and [`mcpm exec`](exec.md).

Running these commands against a Velocity node workspace automatically routes to [Velocity node stop, kill, and wait](../node/control.md#mcpm-node-stop).

[简体中文](../../docs-zh/server/control.md)

---

## `mcpm stop`

Send `stop` to shut down a running Minecraft server gracefully, or cancel a pending auto-restart when in the `Restarting` state.

```text
mcpm stop [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-w`, `--wait <MODE>` | Wait mode: `self` (default for Minecraft servers), `none` (do not wait), or `all` (default for Velocity nodes, including cascaded children) |
| `-W`, `--no-wait` | Shorthand for `--wait none`; mutually exclusive with `-w`, `-t`, and `--kill-on-timeout` |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (such as `30s`, `2m`, `1m30s`, `500ms`); mutually exclusive with `-W` and `-w none` |
| `--kill-on-timeout` | Escalate to forced termination if the process has not exited after `--timeout`; requires `-t` |

See [Overview](../README.md) for global options.

### Examples

```sh
# Stop the server gracefully and wait for exit
mcpm stop ./server

# Set a 60-second timeout and force-kill if exceeded
mcpm stop ./server -t 60s --kill-on-timeout

# Send the stop command and return immediately
mcpm stop ./server -W

# Output JSON
mcpm stop ./server --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Shows wait progress on `stderr` in a terminal and prints a single-line result on `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal, prints a single-line stop result on `stdout`:

```text
Stopped · Clean exit (exit code 0) (run 8f3c1e2a)
```

Examples when the target is already stopped or `-W` is passed:

```text
Server is already stopped (Clean exit (exit code 0))
```

```text
Stop sent (run 8f3c1e2a)
```

When redirected (non-terminal), outputs a compact key-value summary:

```text
Stopped server (exit=EXITED(0), run_id=8f3c1e2a)
```

#### JSON

Schema definition:

```ts
type StopOutput = {
  action: "stopped" | "stop_sent" | "cancelled_restart" | "already_stopped" | "killed";
  state: "exited" | "no_managed_run" | "exiting" | "stopping";
  domain: "server" | "node";
  run_id: string | null;
  cancelled_restart: boolean;
  root_killed_on_timeout: boolean;
  subnodes_stopped: number;
  killed_subnodes: {
    path: string;
    run_id: string;
    domain: "server" | "node";
    route: string | null;
  }[];
  exit: ExitReason | null;
};

type ExitReason = {
  kind: "exited" | "crashed" | "killed_by_kacco" | "killed_by_user";
  shell_code: number;
  exit_code: number | null;
  signal: number | null;
  crash_reports: {
    path: string;
    type: string | null;
    desc: string | null;
    time: string | null;
    error: string | null;
  }[];
};
```

Example:

```json
{
  "action": "stopped",
  "state": "exited",
  "domain": "server",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "cancelled_restart": false,
  "root_killed_on_timeout": false,
  "subnodes_stopped": 0,
  "killed_subnodes": [],
  "exit": {
    "kind": "exited",
    "shell_code": 0,
    "exit_code": 0,
    "signal": null,
    "crash_reports": []
  }
}
```

### Notes

- **Idempotency**: Returns exit code `0` when the target is already stopped or has no managed run record.
- **Timeouts and interruption**: Exceeding `--timeout` without `--kill-on-timeout` fails and lists targets that have not exited on `stderr`; passing `--kill-on-timeout` escalates timed-out targets to forced termination. Pressing `Ctrl+C` while waiting exits the client with code `130` while background shutdown continues to completion.

---

## `mcpm kill`

Immediately force-terminate a running managed Java process, or cancel a pending auto-restart.

```text
mcpm kill [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-W`, `--no-wait` | Return immediately after dispatching the kill signal without waiting for final exit |

See [Overview](../README.md) for global options.

### Examples

```sh
# Force-terminate immediately and wait for process exit
mcpm kill ./server

# Dispatch kill and return immediately
mcpm kill ./server -W

# Output JSON
mcpm kill ./server --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line result on `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
Killed · Killed by kacco (exit code 137) (run 8f3c1e2a)
```

When redirected (non-terminal):

```text
Killed server (exit=KilledByKacco(SIGKILL), run_id=8f3c1e2a)
```

#### JSON

Schema definition (see [`mcpm stop`](#json) for `ExitReason`):

```ts
type KillOutput = {
  action: "killed" | "kill_sent" | "already_exited";
  state: "exited" | "no_managed_run" | "killing";
  domain: "server" | "node";
  server: string;
  run_id: string | null;
  exit: ExitReason | null;
};
```

Example:

```json
{
  "action": "killed",
  "state": "exited",
  "domain": "server",
  "server": "/srv/mc/survival",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "exit": {
    "kind": "killed_by_kacco",
    "shell_code": 137,
    "exit_code": null,
    "signal": 9,
    "crash_reports": []
  }
}
```

### Notes

- **Idempotency**: Returns exit code `0` when the process has already exited or has no managed run record.

---

## `mcpm wait`

Event-driven read-only wait until a Minecraft server reaches a specified target lifecycle state.

```text
mcpm wait [OPTIONS] -u <done|rcon|exited> [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-u`, `--until <STATE>` | Required; target state: `done` (startup complete), `rcon` (RCON connected), or `exited` (process exited) |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (such as `60s`, `2m`) |

See [Overview](../README.md) for global options.

### Examples

```sh
# Wait for the server to finish loading (up to 2 minutes)
mcpm wait ./server -u done -t 2m

# Wait for the RCON connection to become ready
mcpm wait ./server -u rcon -t 30s

# Wait for the server to exit completely and output JSON
mcpm wait ./server -u exited --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line arrival receipt on `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
Reached done (run 8f3c1e2a)
```

When redirected (non-terminal):

```text
Reached done (domain=server, state=running, stage=done, rcon=connected, run_id=8f3c1e2a)
```

#### JSON

Schema definition (see [`mcpm stop`](#json) for `ExitReason`):

```ts
type WaitOutput = {
  target: "done" | "rcon" | "exited";
  domain: "server" | "node";
  server: string;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  rcon_status: "connected" | "unavailable" | "unknown" | null;
  exit: ExitReason | null;
};
```

Example:

```json
{
  "target": "done",
  "domain": "server",
  "server": "/srv/mc/survival",
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "state": "running",
  "stage": "done",
  "rcon_status": "connected",
  "exit": null
}
```

### Notes

- **Early exit and unavailable RCON**: If the process exits or crashes before reaching `done` or `rcon`, the command returns an error immediately with the exit reason. Waiting for `rcon` when the current run has RCON disabled or invalidly configured returns an error immediately.
- **No active run**: Waiting for `exited` when no active managed run exists returns exit code `0` immediately.
- **Client interruption**: Pressing `Ctrl+C` while waiting exits the client with code `130` without affecting the running server.
