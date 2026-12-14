# Log inspection (`mcpm node logs`)

View a read-only snapshot of Velocity proxy console output or follow live logs, including retained logs from the most recent exited run and byte-cursor resumption.

Commands on this page are also reachable via top-level `mcpm logs` auto-routing.

[简体中文](../../docs-zh/node/logs.md)

---

## `mcpm node logs`

Print a retained log snapshot from the Velocity node's active run (or most recent exited run) and exit.

```text
mcpm node logs [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-n`, `--lines <LINES>` | Number of trailing logical lines (default `100`); mutually exclusive with `-a` and `--since-cursor` |
| `-a`, `--all` | Output all retained logs (up to 1 MiB each for stdout and stderr); mutually exclusive with `-n` and `--since-cursor` |
| `--source <SOURCE>` | Stream filter: `all` (default), `stdout`, or `stderr` |
| `--since-cursor <SEQ>` | Output only new logs at or after byte cursor `SEQ`; mutually exclusive with `-n` and `-a` |
| `--print-cursor` | Print the final cursor and run ID to `stderr` upon completion in Console mode |

See the [overview](../README.md) for global options.

### Examples

```sh
# View the last 100 log lines
mcpm node logs ./proxy

# View the last 50 lines and print the final cursor
mcpm node logs ./proxy -n 50 --print-cursor

# Resume reading all new logs from a saved cursor
mcpm node logs ./proxy --since-cursor 1024

# View Java stderr output only
mcpm node logs ./proxy --source stderr

# Output a JSON log snapshot
mcpm node logs ./proxy -n 20 --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints logs line by line; `stderr` lines carry the `[java stderr] ` prefix |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Prints log lines to `stdout` (Java `stderr` lines are prefixed with `[java stderr] `):

```text
[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...
[12:00:01 INFO]: Listening on /[0:0:0:0:0:0:0:0]:25577
[12:00:01 INFO]: Done (0.52s)!
[java stderr] WARNING: A restricted method in java.lang.System has been called
```

With `--print-cursor`, prints a cursor summary to `stderr` (`Cursor: 320 (run 9a1b2c3d)` on a terminal, or `cursor=320	run_id=9a1b2c3d` when redirected).

#### JSON

Schema:

```ts
type LogsSnapshotOutput = {
  run_id: string;
  domain: "node" | "server";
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
  "run_id": "9a1b2c3d",
  "domain": "node",
  "server": "/srv/proxy",
  "source_filter": "all",
  "oldest_cursor": 0,
  "latest_cursor": 320,
  "cursor": 320,
  "gaps": [],
  "entries": [
    {
      "seq": 0,
      "source": "stdout",
      "text": "[12:00:01 INFO]: Booting up Velocity 4.3.1 (git-abc1234-b45)...",
      "terminated": true
    },
    {
      "seq": 280,
      "source": "stdout",
      "text": "[12:00:01 INFO]: Done (0.52s)!",
      "terminated": true
    }
  ]
}
```

### Notes

- **Retention limit**: Managed log buffers retain the most recent 1 MiB each for `stdout` and `stderr`; a `gap` is reported if the requested cursor predates the oldest retained position.
- **Inspecting exited runs**: Retained logs from the most recent managed run remain readable after the node exits.

---

## `mcpm node logs -f`

Continuously follow live console output from a running Velocity node until the Java process exits or `Ctrl+C` is pressed.

```text
mcpm node logs -f [OPTIONS] [PATH]
```

### Options

Supports all filtering and cursor options from [`mcpm node logs`](#options), plus `-f`/`--follow`:

| Option | Description |
| --- | --- |
| `-f`, `--follow` | Continuously follow live log output |

See the [overview](../README.md) for global options.

### Examples

```sh
# Follow the last 100 lines and live output
mcpm node logs ./proxy -f

# Resume live following from a previously recorded cursor
mcpm node logs ./proxy -f --since-cursor 320

# Follow as an NDJSON event stream
mcpm node logs ./proxy -f --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Continuously streams live log lines |
| `json` | `--json` / `--format json` | Emits one compact NDJSON event per line |

### Output format

#### Console

Streams live log lines in the same format as [`mcpm node logs` · Console](#console). If a retention gap occurs, prints `output gap <from>..<to> (retention exceeded)` to `stderr`. When `--print-cursor` is passed, prints the final cursor to `stderr` upon exit.

#### JSON

Schema (one compact NDJSON event per line):

```ts
type LogsEvent =
  | { event: "log"; seq: number; source: "stdout" | "stderr"; text: string; terminated: boolean }
  | { event: "gap"; from: number; to: number }
  | { event: "end"; run_id: string; domain: "node" | "server"; cursor: number; finished: boolean; interrupted: boolean };
```

Examples:

```json
{"event":"log","seq":280,"source":"stdout","text":"[12:00:01 INFO]: Done (0.52s)!","terminated":true}
```

```json
{"event":"gap","from":1024,"to":4096}
```

```json
{"event":"end","run_id":"9a1b2c3d","domain":"node","cursor":5120,"finished":false,"interrupted":true}
```

### Notes

- **Client disconnect**: Pressing `Ctrl+C` exits the client with code `130` while the Velocity proxy continues running in the background.
