# Log inspection (`mcpm logs`)

Read-only inspection of a managed Minecraft server's console output snapshot or live log stream, supporting retained logs from the most recent exited run and incremental byte-cursor resume.

Running `mcpm logs` against a Velocity node workspace automatically routes to [Velocity node logs](../node/logs.md#mcpm-node-logs).

[简体中文](../../docs-zh/server/logs.md)

---

## `mcpm logs`

Output a snapshot of retained logs from the current run (or the most recent exited run) of a Minecraft server and exit.

```text
mcpm logs [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-n`, `--lines <LINES>` | Number of trailing logical lines (default `100`); mutually exclusive with `-a` and `--since-cursor` |
| `-a`, `--all` | Output all retained logs (up to 1 MiB each for stdout and stderr); mutually exclusive with `-n` and `--since-cursor` |
| `--source <SOURCE>` | Stream filter: `all` (default), `stdout`, or `stderr` |
| `--since-cursor <SEQ>` | Output only logs from byte cursor `SEQ` onward; mutually exclusive with `-n` and `-a` |
| `--print-cursor` | Print the final byte cursor and run ID to `stderr` upon completion in Console mode |

See [Overview](../README.md) for global options.

### Examples

```sh
# View the last 100 log lines
mcpm logs ./server

# View the last 50 lines and print the final cursor
mcpm logs ./server -n 50 --print-cursor

# Resume all new logs from a given cursor
mcpm logs ./server --since-cursor 1048576 --print-cursor

# View Java stderr output only
mcpm logs ./server -a --source stderr

# Output a JSON log snapshot
mcpm logs ./server -n 20 --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints log lines line by line, prefixing `stderr` lines with `[java stderr] ` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

`stdout` prints sanitized log lines (Java `stderr` lines carry a `[java stderr] ` prefix):

```text
[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4
[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type "help"
[java stderr] WARNING: A restricted method in java.lang.System has been called
```

With `--print-cursor`, `stderr` appends a cursor line (`Cursor: 1842 (run 8f3c1e2a)` in a terminal, or `cursor=1842	run_id=8f3c1e2a` when redirected).

#### JSON

Schema definition:

```ts
type LogsSnapshotOutput = {
  run_id: string;
  domain: "server" | "node";
  server: string;
  source_filter: "all" | "stdout" | "stderr";
  oldest_cursor: number;
  latest_cursor: number;
  cursor: number;
  gaps: {
    from: number;
    to: number;
  }[];
  entries: {
    seq: number;
    source: "stdout" | "stderr";
    text: string;
    terminated: boolean;
  }[];
};
```

Example:

```json
{
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "domain": "server",
  "server": "/srv/mc/survival",
  "source_filter": "all",
  "oldest_cursor": 0,
  "latest_cursor": 1842,
  "cursor": 1842,
  "gaps": [],
  "entries": [
    {
      "seq": 0,
      "source": "stdout",
      "text": "[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4",
      "terminated": true
    },
    {
      "seq": 1768,
      "source": "stdout",
      "text": "[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"",
      "terminated": true
    }
  ]
}
```

### Notes

- **Retention buffer and gaps**: Managed log retention keeps the latest 1 MiB each for `stdout` and `stderr`. If `--since-cursor` falls behind the oldest retained position, the missing range is reported on `stderr` in Console mode or in `gaps` in JSON mode; cursors beyond the latest position return an error.
- **Inspecting exited runs**: Retained logs from the most recent managed run remain readable after the server exits.

---

## `mcpm logs -f`

Follow live console output from a running Minecraft server until the Java process exits or `Ctrl+C` is pressed.

```text
mcpm logs -f [OPTIONS] [PATH]
```

### Options

Supports all filtering and cursor options from [`mcpm logs`](#options), with `-f`/`--follow` enabled:

| Option | Description |
| --- | --- |
| `-f`, `--follow` | Continuously follow live log output |

See [Overview](../README.md) for global options.

### Examples

```sh
# Follow the last 100 lines and subsequent live output
mcpm logs ./server -f

# Follow starting from the last 50 lines
mcpm logs ./server -n 50 -f

# Follow continuously from a previously recorded cursor
mcpm logs ./server -f --since-cursor 1842

# Follow a remote server's logs as an NDJSON event stream
mcpm --ssh 'ssh user@host' logs /srv/minecraft -f --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Continuously streams live log lines |
| `json` | `--json` / `--format json` | Emits one compact NDJSON event per line |

### Output format

#### Console

Continuously prints live log lines (same format as [`mcpm logs` · Console](#console)). When a retention gap occurs, prints `output gap <from>..<to> (retention exceeded)` to `stderr`; if `--print-cursor` is passed, prints the final cursor to `stderr` on exit.

#### JSON

Schema definition (one compact NDJSON event per line):

```ts
type LogsEvent =
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "gap"; from: number; to: number }
  | { event: "end"; run_id: string; domain: "server" | "node"; cursor: number; finished: boolean; interrupted: boolean };
```

Examples:

```json
{"event":"log","seq":1768,"source":"stdout","text":"[12:00:03] [Server thread/INFO]: Done (2.148s)! For help, type \"help\"","terminated":true}
```

```json
{"event":"gap","from":1024,"to":4096}
```

```json
{"event":"end","run_id":"8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123","domain":"server","cursor":5120,"finished":false,"interrupted":true}
```

### Notes

- **Exited instances and interruption**: Running `-f` on an exited instance prints retained logs and exits with code `0`. Pressing `Ctrl+C` while following exits the client with code `130` (emitting an `end` event with `interrupted: true` in JSON mode) without affecting the running server.
