# Command execution (`mcpm exec`)

Send a single console command or a batch of commands to a running Minecraft server without entering the interactive console, supporting synchronous RCON responses and asynchronous stdin delivery.

Running `mcpm exec` against a Velocity node workspace automatically routes to [Velocity node command execution](../node/exec.md#mcpm-node-exec).

[简体中文](../../docs-zh/server/exec.md)

---

## `mcpm exec`

Send a single console command to a running Minecraft server.

```text
mcpm exec [OPTIONS] [--] <COMMAND...>
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-r`, `--require-rcon` | Require execution over RCON; return an error if RCON is unavailable instead of falling back to stdin |
| `-f`, `--force` | Allow sending a command before the server reaches the `Done` stage |
| `--command-id <ID>` | Explicit idempotency key (1–128 bytes); generates a UUID automatically when omitted |
| `<COMMAND...>` | Console command; multiple arguments are joined into one line with single spaces |

See [Overview](../README.md) for global options.

### Examples

```sh
# List online players
mcpm exec -s ./server "list"

# Require RCON to update a game rule
mcpm exec -s ./server -r "gamerule keepInventory true"

# Use -- when command arguments start with - (such as negative coordinates)
mcpm exec -s ./server -- tp Steve -10 64 -20

# Specify an idempotency key and output JSON
mcpm exec -s ./server -r --command-id save-001 "save-all" --json

# Send a command to a remote server
mcpm --ssh 'ssh user@host' exec -s /srv/minecraft -r "list"
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints non-empty RCON responses to `stdout`; prints empty-response notices, stdin delivery notices, and diagnostics to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

When executed over RCON with non-empty output, prints sanitized text to `stdout`:

```text
There are 0 of a max of 20 players online:
```

When RCON returns an empty response, prints to `stderr`:

```text
Command completed (no output)
```

When delivered asynchronously via stdin, prints to `stderr` in a terminal:

```text
Sent via stdin (no synchronous output; inspect logs with `mcpm logs`)
```

When redirected (non-terminal) and delivered via stdin, prints to `stderr`:

```text
sent via stdin (no synchronous output)
```

#### JSON

Schema definition:

```ts
type ExecResult = {
  run_id: string;
  domain: "server" | "node";
  command_id: string;
  command: string;
  status: "accepted" | "exited";
  channel: "rcon" | "stdin";
  outcome: "completed" | "sent" | "unknown";
  output: string | null; // synchronous RCON output body; null for stdin delivery
  diagnostic: string | null; // additional context such as channel fallback; null if none
};
```

Example:

```json
{
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "domain": "server",
  "command_id": "save-001",
  "command": "list",
  "status": "accepted",
  "channel": "rcon",
  "outcome": "completed",
  "output": "There are 0 of a max of 20 players online:",
  "diagnostic": null
}
```

### Notes

- **Readiness and channel behavior**: Requires the server to be in `Running · Done` by default (overridable with `-f`), and returns an error if the instance has exited. Forwards server commands verbatim without parsing interactive built-ins such as `@stop` or `@detach` (use [`mcpm stop` / `mcpm kill`](control.md) for lifecycle control).
- **Single-line and size limit**: Commands are forwarded as a single line up to 16 KiB.
- **Cross-process idempotency**: Retrying within the same run using the same `--command-id` and identical command text returns the recorded result without re-executing; reusing an ID with different command text returns an error.

---

## `mcpm exec -i`

Read multiple non-empty commands line by line from standard input and execute them sequentially, stopping at the first error.

```text
mcpm exec [OPTIONS] -i
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-i`, `--stdin` | Read non-empty commands line by line from standard input and execute sequentially; mutually exclusive with `<COMMAND...>` and `--command-id` |
| `-r`, `--require-rcon` | Require every command to execute over RCON |
| `-f`, `--force` | Allow sending commands before the server reaches the `Done` stage |

See [Overview](../README.md) for global options.

### Examples

```sh
# Pipe multiple RCON commands in sequence
printf 'say Maintenance soon\nsave-all\n' | mcpm exec -s ./server -r -i

# Stream per-command results as NDJSON
printf 'list\nsave-all\n' | mcpm exec -s ./server -r -i --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints each command's response or delivery notice following single-command rules |
| `json` | `--json` / `--format json` | Emits one compact NDJSON line immediately after each command completes |

### Output format

#### Console

Prints each command's RCON response (or `stderr` delivery notice) in input order:

```text
There are 0 of a max of 20 players online:
Saved the game
```

#### JSON

Uses the same `ExecResult` schema as [`mcpm exec`](#json), emitting one compact NDJSON line per command:

```json
{"run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","command_id":"cmd-1","command":"list","status":"accepted","channel":"rcon","outcome":"completed","output":"There are 0 of a max of 20 players online:","diagnostic":null}
```

```json
{"run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","command_id":"cmd-2","command":"save-all","status":"accepted","channel":"rcon","outcome":"completed","output":"Saved the game","diagnostic":null}
```

### Notes

- **Blank lines and stop-on-error**: Blank lines on standard input are skipped automatically; if any command fails, remaining lines stop executing and the command exits with code `1`.
