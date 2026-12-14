# Status monitoring (`mcpm node status`)

Query Velocity node lifecycle state, planned proxy port, TCP listeners, and cluster topology in read-only mode, or start continuously refreshing live monitoring.

Commands on this page are also reachable via top-level `mcpm status` auto-routing.

[简体中文](../../docs-zh/node/status.md)

---

## `mcpm node status`

Query a Velocity node's lifecycle state, process details, planned proxy port, TCP listen addresses, and active listener count. When `[cluster]` is configured, traverses and displays the live cluster topology.

```text
mcpm node status [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `--no-graph` | Query only the current node without traversing the `[cluster]` topology |
| `-H`, `--headers` | Emit column headers on the first line in **TSV** mode |
| `--columns <COLS>` | Select **TSV** output columns (comma-separated); combinable with `--column` |
| `--column <COL>` | Select a single **TSV** output column (repeatable) |

See the [overview](../README.md) for global options.

### Examples

```sh
# Query node and cluster topology status
mcpm node status ./proxy

# Query only the root proxy (skipping cluster topology)
mcpm node status ./proxy --no-graph

# Output TSV with headers
mcpm node status ./proxy --tsv --headers

# Select specific TSV columns
mcpm node status ./proxy --tsv -H --columns route,state,stage,planned_addr,flag

# Output JSON
mcpm node status ./proxy --json

# Query status of a remote node
mcpm --ssh 'ssh user@host' node status /srv/velocity
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Colored summary and `Root:` topology tree on a terminal; key-value block and indented list when redirected |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Tab-separated table; supports `-H` and `--columns` |
| `json` | `--json` / `--format json` | Single JSON object (`mode` distinguishes standalone vs. cluster) |

### Output format

#### Console

On a terminal (cluster view):

```text
Velocity · Running · Done
Node:       /srv/proxy
Run ID:     9a1b2c3d
Origin:     direct
Process:    PID 51200 · up 12m 30s
Proxy port: 25577 (velocity.toml) · listening 0.0.0.0:25577
Java TCP:   0.0.0.0:25577
Channel:    stdin
Listeners:  1

Root:
├─── lobby  [Paper]   Running · Done  127.0.0.1:25565 (inherit)  [owned]
└─── game   [Fabric]  Running · Done  127.0.0.1:30000 (auto)     [owned]
```

When redirected with explicit `--console`:

```text
domain: node
state: running
stage: done
node: /srv/proxy
run_id: 9a1b2c3d
origin: direct
pid: 51200
uptime_ms: 750000
planned_port: 25577 (velocity.toml)
listen: 0.0.0.0:25577
java_listen: 0.0.0.0:25577
channel: stdin
listeners: 1

cluster:
  - lobby [paper] running (done) addr=127.0.0.1:25565 policy=inherit on_stop=owned flag=ok target=/srv/lobby
  - game [fabric] running (done) addr=127.0.0.1:30000 policy=auto on_stop=owned flag=ok target=/srv/game
```

#### TSV

All selectable column names (27 columns; columns inapplicable to the current view output an empty string):

```text
parent_path  route  target_kind  target  domain  loader  state  stage  run_id  pid  uptime_ms
planned_port  port_source  planned_addr  routed_addr  listen  listening  java_listen
rcon_endpoint  rcon_listen  rcon_status  listeners  port_policy  on_stop  origin  flag  detail
```

**Standalone default 13 columns** (when `[cluster]` is absent or `--no-graph` is passed):

```text
target	state	stage	run_id	pid	uptime_ms	planned_port	port_source	listen	java_listen	listeners	origin	detail
/srv/proxy	running	done	9a1b2c3d	51200	750000	25577	velocity.toml	0.0.0.0:25577	0.0.0.0:25577	1	direct	
```

| Column | Description |
| --- | --- |
| `target` | Canonical node path |
| `state` | Managed state (`no_managed_run` / `running` / `stopping` / `killing` / `restarting` / `exited`) |
| `stage` | Run stage (`starting` / `done` / `stopping` / `exited`) |
| `run_id` | Managed run ID |
| `pid` | Java process PID |
| `uptime_ms` | Uptime in milliseconds |
| `planned_port` | Planned proxy port number |
| `port_source` | Port source (`argument` / `velocity.toml`) |
| `listen` | Listening addresses matching the planned port |
| `java_listen` | All TCP listen addresses across the Java process tree |
| `listeners` | Active listener count |
| `origin` | Launch origin (`direct` or `cluster:...`) |
| `detail` | Exit reason or restart countdown details |

**Cluster topology default 17 columns** (row 1 is the root proxy itself, followed by sub-server edges in DFS order):

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok
/srv/proxy	game	managed	/srv/game	server	fabric	running	done	e5f6a7b8	51280	127.0.0.1:30000	127.0.0.1:30000	true	auto	owned	cluster:game@/srv/proxy#9a1b2c3d	ok
```

`flag` values: `ok`, `shared`, `cycle`, `drift`, `offline`, `error`.

#### JSON

Schema:

```ts
type StatusOutput =
  | ({ mode: "single" } & SingleStatus)
  | {
      mode: "cluster";
      root: SingleStatus;
      graph: {
        root_path: string;
        root_loader: string;
        root_routes: Record<string, string>;
        shared_targets: string[];
        children: ClusterNode[];
      };
    };

type SingleStatus = {
  domain: "node" | "server";
  server: string;
  managed: boolean;
  run_id: string | null;
  state: "no_managed_run" | "running" | "stopping" | "killing" | "restarting" | "exited";
  stage: string | null;
  chunk_progress: number | null; // null for Velocity nodes
  origin: Origin | null;
  channel: { communication: string; actual: string } | null;
  logs: { oldest: number; latest: number } | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  live: {
    listeners: number;
    process: {
      pid: number;
      uptime_ms: number;
      planned_port: { port: number; source: string } | null;
      network_available: boolean;
      listen: string[];
      java_listen: string[];
      rcon: null;
    } | null;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};

type ClusterNode = {
  parent_path: string;
  route: string;
  target_kind: "managed" | "external";
  target: string;
  domain: "node" | "server" | null;
  loader: string | null;
  state: string;
  stage: string | null;
  run_id: string | null;
  pid: number | null;
  uptime_ms: number | null;
  planned_port: number | null;
  planned_addr: string | null;
  routed_addr: string | null;
  listening: boolean | null;
  port_policy: string | null;
  on_stop: "keep" | "owned" | "always" | null;
  spawned_by_parent: boolean;
  origin: Origin | null;
  restarting: Restarting | null;
  exit: ExitReason | null;
  flag: "ok" | "shared" | "cycle" | "drift" | "offline" | "error";
  drift_detail: string | null;
  error: string | null;
  children: ClusterNode[];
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

Example (standalone):

```json
{
  "mode": "single",
  "domain": "node",
  "server": "/srv/proxy",
  "managed": true,
  "run_id": "9a1b2c3d",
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
    "communication": "stdin",
    "actual": "stdin"
  },
  "logs": {
    "oldest": 0,
    "latest": 320
  },
  "restarting": null,
  "exit": null,
  "live": {
    "listeners": 1,
    "process": {
      "pid": 51200,
      "uptime_ms": 750000,
      "planned_port": {
        "port": 25577,
        "source": "velocity.toml"
      },
      "network_available": true,
      "listen": ["0.0.0.0:25577"],
      "java_listen": ["0.0.0.0:25577"],
      "rcon": null
    }
  },
  "remote": null
}
```

Example (cluster):

```json
{
  "mode": "cluster",
  "root": {
    "domain": "node",
    "server": "/srv/proxy",
    "managed": true,
    "run_id": "9a1b2c3d",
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
      "communication": "stdin",
      "actual": "stdin"
    },
    "logs": {
      "oldest": 0,
      "latest": 320
    },
    "restarting": null,
    "exit": null,
    "live": {
      "listeners": 1,
      "process": {
        "pid": 51200,
        "uptime_ms": 750000,
        "planned_port": {
          "port": 25577,
          "source": "velocity.toml"
        },
        "network_available": true,
        "listen": ["0.0.0.0:25577"],
        "java_listen": ["0.0.0.0:25577"],
        "rcon": null
      }
    },
    "remote": null
  },
  "graph": {
    "root_path": "/srv/proxy",
    "root_loader": "velocity",
    "root_routes": {
      "lobby": "127.0.0.1:25565"
    },
    "shared_targets": [],
    "children": [
      {
        "parent_path": "/srv/proxy",
        "route": "lobby",
        "target_kind": "managed",
        "target": "/srv/lobby",
        "domain": "server",
        "loader": "paper",
        "state": "running",
        "stage": "done",
        "run_id": "a1b2c3d4",
        "pid": 51240,
        "uptime_ms": 745000,
        "planned_port": 25565,
        "planned_addr": "127.0.0.1:25565",
        "routed_addr": "127.0.0.1:25565",
        "listening": true,
        "port_policy": "inherit",
        "on_stop": "owned",
        "spawned_by_parent": true,
        "origin": {
          "kind": "cluster",
          "parent": "/srv/proxy",
          "parent_run_id": "9a1b2c3d",
          "route": "lobby"
        },
        "restarting": null,
        "exit": null,
        "flag": "ok",
        "drift_detail": null,
        "error": null,
        "children": []
      }
    ]
  }
}
```

### Notes

- **Six managed states**: `No managed run`, `Running` (`Starting` / `Done` / `Stopping` / `Exited`), `Stopping`, `Killing`, `Restarting`, and `Exited`; all return with exit code `0`.
- **Planned proxy port resolution**: Prefers launch arguments (`proxy.port`, `-p`, `-O`, or `--port` in `proxy.extraArguments`, recorded as source `argument`); falls back to `bind` in `<workingDirectory>/velocity.toml` (recorded as source `velocity.toml`).
- **Cluster node annotations**: The topology tree marks nodes with `[owned]`, `[keep]`, `[always]`, `[shared]`, `[shared ↑]`, `[drift: ...]`, `[cycle]`, `[offline]`, and `[error: ...]`.

---

## `mcpm node status -d`

Continuously poll and display live status updates for a Velocity node and its cluster on a fixed interval, supporting TUI, streaming Console, streaming TSV, and NDJSON.

```text
mcpm node status -d [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-d`, `--dynamic` | Enable continuous polling dynamic status mode |
| `--interval <DURATION>` | Polling interval (default `1s`, minimum `100ms`) |
| `--no-graph` | Monitor only the current node without traversing cluster topology |
| `-H`, `--headers` | Emit column headers on the first snapshot only in **TSV** mode |
| `--columns <COLS>` / `--column <COL>` | Select **TSV** output columns |

See the [overview](../README.md) for global options.

### Examples

```sh
# Open live TUI monitoring (default 1s interval)
mcpm node status ./proxy -d

# Poll every 500 milliseconds
mcpm node status ./proxy -d --interval 500ms

# Stream timestamped Console snapshots
mcpm node status ./proxy -d --console

# Stream TSV snapshots with headers on the first snapshot only
mcpm node status ./proxy -d --tsv --headers

# Stream NDJSON snapshots
mcpm node status ./proxy -d --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Live updating view with shortcuts to switch to `attach`, force an immediate poll, and scroll |
| `console` | `--console` (or non-terminal fallback) | Streams timestamped status snapshots on each interval |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Streams TSV snapshots separated by blank lines |
| `json` | `--json` / `--format json` | Emits one compact NDJSON status snapshot per interval |

### Output format

#### TUI

Displays the last update timestamp, polling interval, and action shortcuts at the top, followed by the same status and topology view as `mcpm node status`:

```text
Updated 12:05:10 (every 1s)  ·  [a] attach  [r] refresh  [q] quit

Velocity · Running · Done
Node:       /srv/proxy
Run ID:     9a1b2c3d
Origin:     direct
Process:    PID 51200 · up 17m 40s
Proxy port: 25577 (velocity.toml) · listening 0.0.0.0:25577
Java TCP:   0.0.0.0:25577
Channel:    stdin
Listeners:  1

Root:
├─── lobby  [Paper]   Running · Done  127.0.0.1:25565 (inherit)  [owned]
└─── game   [Fabric]  Running · Done  127.0.0.1:30000 (auto)     [owned]
```

| Key | Action |
| --- | --- |
| `q` / `Esc` / `Ctrl+C` | Exit dynamic monitoring (Velocity keeps running in the background) |
| `a` | Switch into the console attachment (prioritizing `Root`) |
| `r` | Trigger an immediate status poll |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | Scroll the cluster list up or down |

#### Console

Each poll prints a timestamped header followed by the current status snapshot:

```text
─── 12:05:10 (every 1s) ───
Velocity · Running · Done
Node:       /srv/proxy
...
```

When redirected with explicit `--console`, uses a `[HH:MM:SS interval=1s]` header followed by key-value lines:

```text
[12:05:10 interval=1s]
domain: node
state: running
stage: done
node: /srv/proxy
...
```

#### TSV

Consecutive snapshots are separated by a blank line; passing `-H`/`--headers` prints the header row on the first snapshot only:

```text
parent_path	route	target_kind	target	domain	loader	state	stage	run_id	pid	planned_addr	routed_addr	listening	port_policy	on_stop	origin	flag
		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok

		managed	/srv/proxy	node	velocity	running	done	9a1b2c3d	51200	0.0.0.0:25577		true			direct	ok
/srv/proxy	lobby	managed	/srv/lobby	server	paper	running	done	a1b2c3d4	51240	127.0.0.1:25565	127.0.0.1:25565	true	inherit	owned	cluster:lobby@/srv/proxy#9a1b2c3d	ok
```

#### JSON

Emits one compact [`StatusOutput`](#json) object per polling interval to `stdout` (NDJSON):

```json
{"mode":"single","domain":"node","server":"/srv/proxy","managed":true,"run_id":"9a1b2c3d","state":"running","stage":"done","chunk_progress":null,"origin":{"kind":"direct","parent":null,"parent_run_id":null,"route":null},"channel":{"communication":"stdin","actual":"stdin"},"logs":{"oldest":0,"latest":320},"restarting":null,"exit":null,"live":{"listeners":1,"process":{"pid":51200,"uptime_ms":750000,"planned_port":{"port":25577,"source":"velocity.toml"},"network_available":true,"listen":["0.0.0.0:25577"],"java_listen":["0.0.0.0:25577"],"rcon":null}},"remote":null}
```

### Notes

- **Fault-tolerant polling**: On a transient query error, prints an error notice and continues polling on the next interval (in JSON mode, emits a single-line error JSON on `stderr` and keeps running).
- **Clean termination**: Exits cleanly when the downstream pipe closes or `Ctrl+C` is pressed.
