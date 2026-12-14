# Status query (`mcpm status`)

Read-only query of a managed Minecraft server's lifecycle state, process details, game port and TCP listeners, RCON connection status, and active listener count.

Running `mcpm status` against a Velocity node workspace automatically routes to [Velocity node status](../node/status.md#mcpm-node-status) (which supports cluster topology views and [`-d`/`--dynamic`](../node/status.md#mcpm-node-status--d) live monitoring).

[简体中文](../../docs-zh/server/status.md)

---

## `mcpm status`

Query the current managed runtime state, planned game port, RCON endpoint, and actual TCP listeners of a Minecraft server.

```text
mcpm status [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-H`, `--headers` | Print column headers on the first line in **TSV** mode |
| `--columns <COLS>` | Select **TSV** output columns (comma-separated); combinable with `--column` |
| `--column <COL>` | Select a single **TSV** output column; repeatable |
| `-d`, `--dynamic` | Enable continuous polling live monitor (Velocity nodes only) |
| `--interval <DURATION>` | Polling interval for live monitoring; requires `-d` (Velocity nodes only) |
| `--no-graph` | Query only the node itself, skipping cluster topology (Velocity nodes only) |

See [Overview](../README.md) for global options.

### Examples

```sh
# Query local server status
mcpm status ./server

# Output TSV with headers
mcpm status ./server --tsv --headers

# Extract selected TSV columns
mcpm status ./server --tsv -H --columns state,stage,pid,rcon_status

# Output JSON
mcpm status ./server --json

# Query a Remote workspace or explicit SSH target
mcpm status ./workspace
mcpm --ssh 'ssh user@host' status /srv/minecraft
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Displays an aligned status block in a terminal; outputs key-value pairs when redirected |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Outputs a tab-separated table; supports `-H` and `--columns` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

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

When redirected with explicit `--console`:

```text
domain: server
state: running
stage: done
server: /srv/mc/survival
run_id: 8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123
origin: direct
pid: 48210
uptime_ms: 8075000
planned_port: 25565 (properties)
listen: 0.0.0.0:25565, [::]:25565
rcon: localhost:25575 (default, listen=127.0.0.1:25575, status=connected)
channel: rcon (policy=auto)
listeners: 2
```

#### TSV

All available columns (27 columns; columns inapplicable to the current view output empty strings):

```text
parent_path  route  target_kind  target  domain  loader  state  stage  run_id  pid  uptime_ms
planned_port  port_source  planned_addr  routed_addr  listen  listening  java_listen
rcon_endpoint  rcon_listen  rcon_status  listeners  port_policy  on_stop  origin  flag  detail
```

A single Minecraft server outputs 15 columns by default:

```text
target	state	stage	run_id	pid	uptime_ms	planned_port	port_source	listen	rcon_endpoint	rcon_listen	rcon_status	listeners	origin	detail
/srv/mc/survival	running	done	8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123	48210	8075000	25565	properties	0.0.0.0:25565,[::]:25565	localhost:25575	127.0.0.1:25575	connected	2	direct	
```

| Column | Description |
| --- | --- |
| `target` | Canonical server path on the target host |
| `state` | `no_managed_run` / `running` / `stopping` / `killing` / `restarting` / `exited` |
| `stage` | `starting_or_unknown` / `generating_chunks` / `done` / `stopping` / `exited`, or empty |
| `run_id` | Managed run ID |
| `pid` | Current Java process PID |
| `uptime_ms` | Uptime in milliseconds |
| `planned_port` | Planned game port number (`1`–`65535`) |
| `port_source` | Port source: `argument` or `properties` |
| `listen` | Listening addresses matching the planned game port (comma-separated) |
| `rcon_endpoint` | Configured RCON endpoint (`<host>:<port>`) |
| `rcon_listen` | Listening addresses matching the RCON endpoint (comma-separated) |
| `rcon_status` | `connected` / `unavailable` / `unknown`, or empty |
| `listeners` | Number of active command-result listeners |
| `origin` | Launch origin (`direct` or `cluster:<route>@<parent>[#<parent_run_id>]`) |
| `detail` | Chunk generation progress, auto-restart countdown, or exit reason details |

#### JSON

Schema definition (when routed to a Velocity cluster, `mode` is `"cluster"`; see [`mcpm node status`](../node/status.md#json) for the full cluster schema):

```ts
type StatusOutput = {
  mode: "single";
  domain: "server" | "node";
  server: string;
  managed: boolean;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage:
    | "starting_or_unknown"
    | "generating_chunks"
    | "done"
    | "stopping"
    | "exited"
    | null;
  chunk_progress: number | null; // 0-100 during generating_chunks
  origin: Origin | null;
  channel: {
    communication: "auto" | "rcon" | "stdin";
    actual: "rcon" | "stdin";
  } | null;
  logs: {
    oldest: number;
    latest: number;
  } | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  live: {
    listeners: number;
    process: {
      pid: number;
      uptime_ms: number;
      planned_port: {
        port: number;
        source: "argument" | "properties";
      } | null;
      network_available: boolean;
      listen: string[];
      java_listen: string[];
      rcon: {
        config: "configured" | "disabled" | "invalid";
        host: string | null;
        port: number | null;
        default_port: boolean | null;
        listen: string[] | null;
        status: "connected" | "unavailable" | "unknown" | null;
      } | null;
    } | null;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};

type Origin = {
  kind: "direct" | "cluster";
  parent: string | null;
  parent_run_id: string | null;
  route: string | null;
};

type Restarting = {
  previous_exit: ExitReason;
  rule: string;
  attempt: number;
  delay_ms: number;
  remaining_ms: number;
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
  "mode": "single",
  "domain": "server",
  "server": "/srv/mc/survival",
  "managed": true,
  "run_id": "8f3c1e2a-4b12-4d9a-9c10-2e7f91b0a123",
  "state": "running",
  "stage": "done",
  "chunk_progress": null,
  "origin": {
    "kind": "direct",
    "parent": null,
    "parent_run_id": null,
    "route": null
  },
  "channel": {
    "communication": "auto",
    "actual": "rcon"
  },
  "logs": {
    "oldest": 0,
    "latest": 1842
  },
  "restarting": null,
  "exit": null,
  "live": {
    "listeners": 2,
    "process": {
      "pid": 48210,
      "uptime_ms": 8075000,
      "planned_port": {
        "port": 25565,
        "source": "properties"
      },
      "network_available": true,
      "listen": ["0.0.0.0:25565", "[::]:25565"],
      "java_listen": ["0.0.0.0:25565", "[::]:25565", "127.0.0.1:25575"],
      "rcon": {
        "config": "configured",
        "host": "localhost",
        "port": 25575,
        "default_port": true,
        "listen": ["127.0.0.1:25575"],
        "status": "connected"
      }
    }
  },
  "remote": null
}
```

### Notes

- **Six managed states**: `No managed run`, `Running`, `Stopping`, `Killing`, `Restarting`, and `Exited` are all normal query outcomes returning exit code `0`. Exit reasons distinguish clean exit (`exited`), crash (`crashed`, with detected crash reports), forced termination by mcpm (`killed_by_kacco`), and external termination (`killed_by_user`).
- **Planned game port source**: Prefers launch arguments (`server.port` in `conf.toml`, `-p`/`-O`, or extra `--port`, recorded as `argument`); otherwise reads `server-port` from `server.properties` in the Java working directory (recorded as `properties`).
- **RCON and TCP listener observation**: RCON configuration is loaded from `server.properties` on each launch or auto-restart; status queries inspect the OS socket table without opening an RCON connection. When the planned port is not listening while Java listens on other TCP ports, Console appends `java listening <addresses>`.
