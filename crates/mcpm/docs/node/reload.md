# Cluster reload (`mcpm node reload`)

This command is also reachable via top-level `mcpm reload`.

[简体中文](../../docs-zh/node/reload.md)

## `mcpm node reload`

Perform a single-tier reload of a Velocity proxy and its direct `[cluster.servers]` sub-servers: reconcile direct sub-servers against the latest `node.toml`, synchronize routes in `velocity.toml`, and send `velocity reload` when the proxy is running.

```text
mcpm node reload [OPTIONS] [PATH]
mcpm reload [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `--no-start` | Reuse already-running sub-servers and sync routes without starting stopped sub-servers |

See the [overview](../README.md) for global options.

### Examples

```sh
# Reconcile direct cluster sub-servers, sync velocity.toml, and hot-reload the proxy
mcpm node reload ./proxy

# Use top-level command without starting stopped sub-servers
mcpm reload ./proxy --no-start

# Output JSON
mcpm node reload ./proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints reload status and direct route breakdown; non-fatal warnings print to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal, prints a summary and `Routes:` list:

```text
Velocity · Reloaded
Node:       /srv/proxy
Proxy:      velocity reload sent

Routes:
  lobby  reused   127.0.0.1:25565 (server)
  game   started  127.0.0.1:30000 (server, run f4e3d2c1)
```

When redirected (non-terminal), prints key-value lines and route entries:

```text
status: reloaded
node: /srv/proxy
proxy: reloaded (running=true)
routes:
  - lobby: reused address=127.0.0.1:25565 port=25565 domain=server target=/srv/lobby
  - game: started address=127.0.0.1:30000 port=30000 domain=server target=/srv/game run_id=f4e3d2c1
```

#### JSON

Schema:

```ts
type ReloadOutput = {
  server: string;
  cluster_configured: boolean;
  proxy_running: boolean;
  reloaded_proxy: boolean;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
  routes: {
    route: string;
    address: string | null;
    action: "external" | "reused" | "started" | "skipped" | "failed";
    target: string | null;
    domain: "server" | "node" | null;
    port: number | null;
    run_id: string | null;
  }[];
  issues: {
    parent: string;
    route: string;
    target: string | null;
    message: string;
  }[];
};
```

Example:

```json
{
  "server": "/srv/proxy",
  "cluster_configured": true,
  "proxy_running": true,
  "reloaded_proxy": true,
  "remote": null,
  "routes": [
    {
      "route": "lobby",
      "address": "127.0.0.1:25565",
      "action": "reused",
      "target": "/srv/lobby",
      "domain": "server",
      "port": 25565,
      "run_id": null
    },
    {
      "route": "game",
      "address": "127.0.0.1:30000",
      "action": "started",
      "target": "/srv/game",
      "domain": "server",
      "port": 30000,
      "run_id": "f4e3d2c1"
    }
  ],
  "issues": []
}
```

### Notes

- **Standalone nodes**: When `[cluster]` is absent, requires Velocity to be running and sends `velocity reload` directly.
- **Single-tier scope**: When `[cluster]` is configured, reconciles only the current node's direct `[cluster.servers]`; run `reload` separately on nested child Velocity nodes.
- **Removed routes**: Sub-servers removed from `[cluster.servers]` are removed from both `velocity.toml` and the shutdown tracking list.
- **Stopped proxy**: In cluster mode, sub-servers can still be reconciled and `velocity.toml` updated while the proxy is stopped; output reports `Cluster synced`.
