# Stop, kill, and wait (`stop`, `kill`, `wait`)

Gracefully stop, force-terminate, and perform event-driven lifecycle waits on a running Velocity node (and its managed `[cluster]` sub-servers).

Commands on this page are also reachable via top-level `mcpm stop`, `mcpm kill`, and `mcpm wait` auto-routing.

[简体中文](../../docs-zh/node/control.md)

---

## `mcpm node stop`

Send `shutdown` to a running Velocity proxy for graceful shutdown (stopping managed cluster sub-servers according to the `onStop` policy in `node.toml`), or cancel a pending automatic restart.

```text
mcpm node stop [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-w`, `--wait <MODE>` | Wait mode: `all` (default, including cascading sub-servers), `self` (current node only), or `none` (do not wait) |
| `-W`, `--no-wait` | Shorthand for `--wait none`; mutually exclusive with `-w`, `-t`, and `--kill-on-timeout` |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (for example `30s`, `2m`); mutually exclusive with `-W` and `-w none` |
| `--kill-on-timeout` | Escalate remaining targets to force-termination on timeout; requires `-t` |

See the [overview](../README.md) for global options.

### Examples

```sh
# Gracefully stop Velocity and wait for all cascading sub-servers to exit
mcpm node stop ./proxy

# Wait only for the root proxy to exit
mcpm stop ./proxy -w self

# Set a 60s timeout and force-kill remaining processes on timeout
mcpm node stop ./proxy -t 60s --kill-on-timeout

# Send shutdown and return immediately
mcpm node stop ./proxy -W

# Output JSON
mcpm node stop ./proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Shows wait progress on `stderr` on a terminal; prints a single-line result to `stdout` on completion |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal, prints a single-line stop result to `stdout`:

```text
Stopped · exited (0) · 2 subnodes stopped (run 9a1b2c3d)
```

Examples when already stopped or when `-W` is passed:

```text
Velocity node is already stopped (exited (0))
```

```text
Stop sent (run 9a1b2c3d)
```

When redirected (non-terminal), prints a compact key-value summary:

```text
Stopped node (exit=exited, subnodes_stopped=2, run_id=9a1b2c3d)
```

#### JSON

Schema:

```ts
type StopOutput = {
  action: "stopped" | "stop_sent" | "cancelled_restart" | "already_stopped" | "killed";
  state: "exited" | "no_managed_run" | "exiting" | "stopping";
  domain: "node" | "server";
  run_id: string | null;
  cancelled_restart: boolean;
  root_killed_on_timeout: boolean;
  subnodes_stopped: number;
  killed_subnodes: {
    path: string;
    run_id: string;
    domain: "node" | "server";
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
  "domain": "node",
  "run_id": "9a1b2c3d",
  "cancelled_restart": false,
  "root_killed_on_timeout": false,
  "subnodes_stopped": 2,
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

- **Idempotency and resumption**: Returns exit code `0` if the target is already stopped or has no managed run. If the root node has exited while cascading sub-servers are still shutting down, running `stop -w all` again resumes waiting for the remaining sub-servers.
- **Cluster `onStop` policy**: On graceful stop or when cancelling an automatic restart, direct managed sub-servers follow the policy recorded in `node.toml` (`keep` leaves them running, `owned` stops sub-servers started by the current parent run, and `always` stops all running managed sub-servers).
- **Interrupting a wait**: Pressing `Ctrl+C` while waiting exits the client with code `130`; dispatched shutdowns continue to completion in the background.
- **Timeouts**: Exceeding `--timeout` without `--kill-on-timeout` fails and lists targets that have not exited on `stderr`; with `--kill-on-timeout`, timed-out targets are force-terminated.

---

## `mcpm node kill`

Immediately force-terminate a running managed Java process, or cancel a pending automatic restart.

```text
mcpm node kill [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-W`, `--no-wait` | Dispatch force-termination and return immediately without waiting for exit |

See the [overview](../README.md) for global options.

### Examples

```sh
# Force-kill immediately and wait for process exit
mcpm node kill ./proxy

# Dispatch force-kill and return immediately
mcpm kill ./proxy -W

# Output JSON
mcpm node kill ./proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line result to `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal:

```text
Killed · killed by kacco (run 9a1b2c3d)
```

When redirected (non-terminal):

```text
Killed node (exit=killed_by_kacco;code=137, run_id=9a1b2c3d)
```

#### JSON

Schema (see [`mcpm node stop`](#json) for `ExitReason`):

```ts
type KillOutput = {
  action: "killed" | "kill_sent" | "already_exited";
  state: "exited" | "no_managed_run" | "killing";
  domain: "node" | "server";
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
  "domain": "node",
  "server": "/srv/proxy",
  "run_id": "9a1b2c3d",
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

- **Idempotency**: Returns exit code `0` when the process has already exited or no managed run exists.
- **Cluster scope**: Force-terminating a Velocity node affects only that node itself, leaving its `[cluster]` sub-servers running.

---

## `mcpm node wait`

Wait in event-driven, read-only mode until a Velocity node reaches the requested lifecycle state.

```text
mcpm node wait [OPTIONS] -u <done|exited> [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-u`, `--until <STATE>` | Required; target state: `done` or `exited` |
| `-t`, `--timeout <DURATION>` | Maximum wait duration (for example `60s`, `2m`) |

See the [overview](../README.md) for global options.

### Examples

```sh
# Wait up to 60s for the proxy to become ready
mcpm node wait ./proxy -u done -t 60s

# Wait until the proxy exits completely
mcpm wait ./proxy -u exited

# Output JSON
mcpm node wait ./proxy -u done --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single-line completion summary to `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal:

```text
Reached done (run 9a1b2c3d)
```

When redirected (non-terminal):

```text
Reached done (domain=node, state=running, stage=done, run_id=9a1b2c3d)
```

#### JSON

Schema (see [`mcpm node stop`](#json) for `ExitReason`):

```ts
type WaitOutput = {
  target: "done" | "exited";
  domain: "node" | "server";
  server: string;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  rcon_status: null;
  exit: ExitReason | null;
};
```

Example:

```json
{
  "target": "done",
  "domain": "node",
  "server": "/srv/proxy",
  "run_id": "9a1b2c3d",
  "state": "running",
  "stage": "done",
  "rcon_status": null,
  "exit": null
}
```

### Notes

- **Early exit**: While waiting for `done`, if the process exits or crashes beforehand, the command returns an error immediately with the exit reason.
- **No active run**: Waiting for `exited` returns success immediately when no active managed run exists.
- **Client interrupt**: Pressing `Ctrl+C` while waiting exits the client with code `130` without affecting the running node.
