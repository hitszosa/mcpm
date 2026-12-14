# Command execution (`mcpm node exec`)

Send console commands non-interactively to a running Velocity node over Java stdin.

Commands on this page are also reachable via top-level `mcpm exec` auto-routing.

[简体中文](../../docs-zh/node/exec.md)

---

## `mcpm node exec`

Send a single console command to a running Velocity node.

```text
mcpm node exec [OPTIONS] [--] <COMMAND...>
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-f`, `--force` | Allow sending a command before the node reaches the `Done` stage |
| `--command-id <ID>` | Explicit idempotency key (1–128 bytes) |
| `<COMMAND...>` | Console command; multiple arguments are joined with spaces into a single line |

See the [overview](../README.md) for global options.

### Examples

```sh
# Query Velocity version and plugin list
mcpm node exec -s ./proxy "velocity info"
mcpm exec -s ./proxy velocity plugins

# Send a command to a sub-server via its cluster route
mcpm exec -s @lobby "list"

# Send with an idempotency key and inspect the JSON response
mcpm node exec -s ./proxy --command-id rel-001 "velocity reload" --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a delivery notice to `stderr` (command output appears in node logs) |
| `json` | `--json` / `--format json` | Outputs a single JSON result object |

### Output format

#### Console

On a terminal, prints to `stderr`:

```text
Sent via stdin (no synchronous output; inspect logs with `mcpm node logs`)
```

When redirected (non-terminal), prints to `stderr`:

```text
sent via stdin (no synchronous output)
```

#### JSON

Schema:

```ts
type ExecResult = {
  run_id: string;
  domain: "node" | "server";
  command_id: string;
  command: string;
  status: "accepted" | "exited";
  channel: "stdin" | "rcon";
  outcome: "sent" | "completed" | "unknown";
  output: string | null; // null for stdin delivery
  diagnostic: string | null;
};
```

Example:

```json
{
  "run_id": "9a1b2c3d",
  "domain": "node",
  "command_id": "rel-001",
  "command": "velocity reload",
  "status": "accepted",
  "channel": "stdin",
  "outcome": "sent",
  "output": null,
  "diagnostic": null
}
```

### Notes

- **Readiness requirement**: Requires `Running · Done` by default; pass `-f`/`--force` to send commands during startup.
- **Command payload**: Commands are delivered verbatim to the Velocity console and must be single-line up to 16 KiB. Inspect command responses with [`mcpm node logs`](logs.md) or [`mcpm node attach`](launch.md#mcpm-node-attach).

---

## `mcpm node exec -i`

Read multiple non-empty commands line by line from stdin and deliver them serially to a running Velocity node, stopping on the first error.

```text
mcpm node exec [OPTIONS] -i
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-i`, `--stdin` | Read non-empty commands line by line from stdin; mutually exclusive with `<COMMAND...>` and `--command-id` |
| `-f`, `--force` | Allow sending commands before the node reaches the `Done` stage |

See the [overview](../README.md) for global options.

### Examples

```sh
# Pipe multiple commands for serial delivery
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i

# Stream one NDJSON result per command
printf 'velocity info\nvelocity plugins\n' | mcpm node exec -s ./proxy -i --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints one delivery notice to `stderr` per command |
| `json` | `--json` / `--format json` | Emits one compact NDJSON line per command as it completes |

### Output format

#### Console

Prints one delivery notice to `stderr` per command in order:

```text
sent via stdin (no synchronous output)
sent via stdin (no synchronous output)
```

#### JSON

Emits one [`ExecResult`](#json) object per line (NDJSON):

```json
{"run_id":"9a1b2c3d","domain":"node","command_id":"cmd-1","command":"velocity info","status":"accepted","channel":"stdin","outcome":"sent","output":null,"diagnostic":null}
```

```json
{"run_id":"9a1b2c3d","domain":"node","command_id":"cmd-2","command":"velocity plugins","status":"accepted","channel":"stdin","outcome":"sent","output":null,"diagnostic":null}
```

### Notes

- **Blank lines and errors**: Blank lines on stdin are skipped automatically; if any line fails to deliver, execution stops immediately with a non-zero exit code.
