# `node.toml` configuration reference

`node.toml` is the mcpm-managed configuration file for a local Velocity node workspace. It declares the Java runtime, launch entry point, process working directory and environment, JVM flags, optional external authentication (`[authlib-injector]`), per-launch proxy options, conditional auto-restart rules (`[[restart_on]]`), and optional cluster orchestration (`[cluster]`).

[简体中文](../../docs-zh/node/config.md)

## Complete template

`mcpm node new` generates a commented `node.toml` with `version = 1` and `[entry]` enabled by default. Validate the file with [`mcpm node config validate`](config-cli.md#mcpm-node-config-conf-validate), or inspect all fields with [`mcpm node config schema`](config-cli.md#mcpm-node-config-conf-schema).

```toml
version = 1

[java]
# executable = "java"                 # Velocity 4.x requires Java 21+

[entry]
type = "jar"                          # "jar" | "class" | "module"
path = "velocity.jar"

[process]
# workingDirectory = "."
# environment = { TZ = "Asia/Shanghai" }

[jvm]
# initialHeap = "512M"
# maximumHeap = "1G"
# maxDirectMemory = "512M"
# collector = "g1"                    # "serial" | "parallel" | "g1" | "zgc" | "shenandoah" | "epsilon"
# alwaysPreTouch = true
extraArguments = []

# [authlib-injector]
# apiUrl = "https://example.com/api/yggdrasil/"
# jar = ""
# noLogFile = true
# mojangNamespace = "default"         # "default" | "enabled" | "disabled"
# mojangProxy = "socks://127.0.0.1:1080"
# legacySkinPolyfill = "default"
# debug = []                          # "verbose" | "authlib" | "dumpClass" | "printUntransformed"
# ignoredPackages = []
# disableHttpd = true
# httpdPort = 0
# noShowServerName = true
# mojangAntiFeatures = "default"
# profileKey = "default"
# usernameCheck = "default"

[proxy]
# port = 25577
extraArguments = []

# [[restart_on]]
# name = "crash-backoff"
# type = "backoff"                    # "simple" | "backoff" | "custom"
# exit_type = "crash"                 # "crash" | "exit" | "killed_by_user" | "killed_by_kacco" | "any"
# initial_delay = "3s"
# max_delay = "2m"
# multiplier = 2.0
# reset_after = "5m"
# max_consecutive = 5

# [cluster]
# portRange = "30000-31000"
# autoStart = true
# overrideAuth = false
# onStop = "owned"                    # "keep" | "owned" | "always"
# host = "127.0.0.1"
# try = ["lobby"]
#
# [cluster.servers]
# lobby  = { path = "../lobby", port = "inherit" }
# game   = { path = "../game", port = "auto" }
# legacy = { address = "192.168.1.20:25565" }
```

---

## Top-level and `[java]`

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `version` | integer | No | Configuration format version; currently `1` (default `1`) |
| `java.executable` | string | No | Java executable name, absolute path, or path relative to the node root; defaults to the host default |

---

## `[entry]`

Required table specifying how Java launches Velocity. Three forms are supported:

```toml
# 1. JAR entry
[entry]
type = "jar"
path = "velocity.jar"

# 2. Main-class entry (pass -cp via jvm.extraArguments)
[entry]
type = "class"
mainClass = "com.velocitypowered.proxy.Velocity"

# 3. Module entry
[entry]
type = "module"
module = "com.velocitypowered.proxy"
mainClass = "com.velocitypowered.proxy.Velocity" # optional
```

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `entry.type` | string | Yes | Entry type: `"jar"`, `"class"`, or `"module"` |
| `entry.path` | string | Required for `jar` | JAR path, resolved relative to `process.workingDirectory` |
| `entry.mainClass` | string | Required for `class` | Main class name (optional for `module`) |
| `entry.module` | string | Required for `module` | Java module name |

If an `[entry]` value starts with `@`, enable `--disable-@files` in `jvm.extraArguments`.

---

## `[process]`

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `process.workingDirectory` | string | No | Working directory relative to the node root; defaults to `.`. `velocity.toml` is located here |
| `process.environment` | table (`string -> string`) | No | Environment variable overrides merged into the Java process environment |

---

## `[jvm]`

Structured options are emitted in table order, followed verbatim by `jvm.extraArguments`:

| Key | Type | Emitted argument | Description |
| --- | --- | --- | --- |
| `jvm.initialHeap` | string | `-Xms<VALUE>` | Initial heap size (for example `"512M"`) |
| `jvm.maximumHeap` | string | `-Xmx<VALUE>` | Maximum heap size (for example `"1G"`) |
| `jvm.maxDirectMemory` | string | `-XX:MaxDirectMemorySize=<VALUE>` | Off-heap Netty packet buffer limit |
| `jvm.collector` | string | `-XX:+Use<GC>` | `serial` / `parallel` / `g1` / `zgc` / `shenandoah` / `epsilon` |
| `jvm.alwaysPreTouch` | boolean | `-XX:+AlwaysPreTouch` / `-XX:-AlwaysPreTouch` | Pre-touch heap memory pages during startup |
| `jvm.extraArguments` | string array | Appended verbatim | Each element is passed as an individual argument |

---

## `[authlib-injector]`

Optional third-party Yggdrasil authentication table. The emitted `-javaagent` and `-Dauthlibinjector.*` options are appended after `jvm.extraArguments`.

| Key | Type | Description |
| --- | --- | --- |
| `authlib-injector.apiUrl` | string | Required when this table is present; authentication server API URL |
| `authlib-injector.jar` | string | When empty, managed at `.mcpm/authlib-injector/authlib-injector.jar`; when non-empty, uses a custom JAR path relative to the node root |
| `authlib-injector.noLogFile` | boolean | Emits `-Dauthlibinjector.noLogFile` when `true` |
| `authlib-injector.mojangNamespace` | string | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.mojangProxy` | string | Proxy URL used by Mojang namespace features |
| `authlib-injector.legacySkinPolyfill` | string | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.debug` | string array | Comma-joined debug options (`verbose` / `authlib` / `dumpClass` / `printUntransformed`) |
| `authlib-injector.ignoredPackages` | string array | Comma-joined extra Java package prefixes to ignore |
| `authlib-injector.disableHttpd` | boolean | Emits `-Dauthlibinjector.disableHttpd` when `true` |
| `authlib-injector.httpdPort` | integer | Built-in HTTP port (`0`–`65535`; `0` selects a random port) |
| `authlib-injector.noShowServerName` | boolean | Emits `-Dauthlibinjector.noShowServerName` when `true` |
| `authlib-injector.mojangAntiFeatures` | string | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.profileKey` | string | `"default"` / `"enabled"` / `"disabled"` |
| `authlib-injector.usernameCheck` | string | `"default"` / `"enabled"` / `"disabled"` |

---

## `[proxy]`

Per-launch Velocity command-line options:

| Key | Type | Emitted argument | Description |
| --- | --- | --- | --- |
| `proxy.port` | integer (`1`–`65535`) | `--port <PORT>` | Overrides the `bind` port in `velocity.toml` for this launch |
| `proxy.extraArguments` | string array | Appended verbatim | Additional Velocity arguments appended after `--port` |

---

## `[cluster]` and `[cluster.servers]`

Optional declarative cluster topology on the same host. Omitting `[cluster]` runs the node as a standalone Velocity instance.

### `[cluster]` global policy

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `cluster.portRange` | string | None | Comma-separated single ports and inclusive ranges (for example `"30000,30010-30100"`) used by `port = "auto"` |
| `cluster.autoStart` | boolean | `true` | `true` starts stopped managed sub-servers automatically; `false` reuses running sub-servers only |
| `cluster.overrideAuth` | boolean | `false` | Propagates the parent node's effective `authlib-injector.apiUrl` when starting managed sub-servers |
| `cluster.onStop` | string | `"owned"` | Sub-server shutdown policy on graceful parent stop: `"keep"` / `"owned"` / `"always"` |
| `cluster.host` | string | `"127.0.0.1"` | Default connection host written to `velocity.toml` `[servers]` for managed sub-servers |
| `cluster.try` | string array | None | Optional `[servers].try` fallback order (each entry must exist in `[cluster.servers]`) |

### `[cluster.servers]` server declarations

Keyed by Velocity route name; supports both **managed workspaces** and **external endpoints**:

```toml
[cluster.servers]
# 1. Local mcpm-managed workspaces (Minecraft servers or nested Velocity nodes)
lobby = { path = "../lobby", port = "inherit" }
game  = { path = "../game", port = "auto", portRange = "30100-30200", onStop = "always", autoStart = true, overrideAuth = true, host = "127.0.0.1" }
mini  = { path = "../mini", port = 25570 }

# 2. External endpoint (written to velocity.toml [servers] only)
legacy = { address = "192.168.1.20:25565" }
```

#### Managed workspace fields

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `path` | string | Yes | Workspace path on the same host (resolved relative to the node root) |
| `port` | string / integer | Yes | `"inherit"` (reuse running or static port), `"auto"` (allocate a free port from `portRange`), or fixed port `1`–`65535` |
| `autoStart` | boolean | No | Overrides `cluster.autoStart` |
| `overrideAuth` | boolean | No | Overrides `cluster.overrideAuth` |
| `onStop` | string | No | Overrides `cluster.onStop` (`"keep"` / `"owned"` / `"always"`) |
| `host` | string | No | Overrides `cluster.host` |
| `portRange` | string | No | Overrides `cluster.portRange` (applies when `port = "auto"`) |

#### External endpoint fields

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `address` | string | Yes | External connection address in `host:port` or `[ipv6]:port` form |

### Cluster behavior rules

- **Route naming**: Route keys must be non-empty, distinct from the reserved names `try` and `root` (case-insensitive), and unique within a tier (ASCII case-insensitive).
- **Shared target consistency**: When multiple routes under the same `[cluster.servers]` point to the same canonical workspace path, their effective `port`, `overrideAuth`, `onStop`, and active `portRange` must match.
- **`overrideAuth` propagation**:
  - Injects the parent node's effective `authlib-injector.apiUrl` (including CLI `-A`) when starting managed sub-servers, preserving the sub-server's remaining `[authlib-injector]` settings. Already-running sub-servers are reused as-is.
  - Passing `-A` explicitly with `launch @route` uses the explicit value and emits a notice.
  - Nested child Velocity nodes inherit the parent `apiUrl` and continue propagating it downward when their own `overrideAuth` is enabled.
- **`onStop` policy** (triggered on graceful parent stop or when cancelling a pending automatic restart):
  - `"keep"`: Leaves sub-servers running.
  - `"owned"`: Gracefully stops sub-servers started by the current parent run.
  - `"always"`: Gracefully stops all still-running managed sub-servers.
  - `kill`, unexpected crashes, and `[[restart_on]]` automatic restarts leave sub-servers running.

---

## CLI shortcuts and overrides

Fields under `[java]`, `[jvm]`, `[authlib-injector]`, and `[proxy]` can be overridden temporarily via `-O KEY=VALUE` during [`mcpm node launch`](launch.md#mcpm-node-launch), or written into the initial template via `-c KEY=VALUE` during [`mcpm node init`](basics.md#mcpm-node-init):

| CLI option | Target field | Description |
| --- | --- | --- |
| `-j`, `--java <EXECUTABLE>` | `java.executable` | Specify the Java executable |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | `jvm.initialHeap` / `jvm.maximumHeap` | Set maximum heap (or both initial and maximum heap) |
| `-G`, `--gc <COLLECTOR>` | `jvm.collector` | Specify the garbage collector |
| `-E`, `--extra <ARGUMENT>` | `jvm.extraArguments` | Append a single JVM argument verbatim after `-O` |
| `-A`, `--auth <API_URL>` | `authlib-injector.apiUrl` | Specify the authentication API URL |
| `-p`, `--port <PORT>` | `proxy.port` | Specify the Velocity `--port` override |
| `-O`, `--override <KEY=VALUE>` | Any managed field | Supports `=`, `+=`, `+`, and `:=` |

Specify each scalar field once per invocation.

---

## Conditional auto-restart (`[[restart_on]]`)

Omitting all `[[restart_on]]` blocks disables automatic restarts. When configured, rules are evaluated from top to bottom on Java process exit, and the first matching rule selects `restart` or `stop`.

```toml
# 1. Fixed-delay restart (simple)
[[restart_on]]
name = "simple-crash"
type = "simple"
exit_type = "crash"
exit_codes = [1]                      # optional
max_runs = 3                          # optional
window = "10m"                        # optional
delay = "5s"                          # default 5s
action = "restart"                    # "restart" (default) | "stop"

# 2. Exponential backoff restart (backoff)
[[restart_on]]
name = "crash-backoff"
type = "backoff"
exit_type = "crash"
initial_delay = "3s"
max_delay = "2m"
multiplier = 2.0
reset_after = "5m"
max_consecutive = 5
action = "restart"

# 3. Custom CEL expression (custom)
[[restart_on]]
name = "custom-rule"
type = "custom"
condition = 'exit.type == "crash" && exit.code != 137 && exits(["crash"], "10m") <= 3'
delay = "5s"
action = "restart"
```

### Common fields

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `name` | string | `#1`, `#2`, ... | Unique rule name |
| `type` | string | Required | Policy type: `"simple"`, `"backoff"`, or `"custom"` |
| `action` | string | `"restart"` | Action on match: `"restart"` or `"stop"` |

### `simple` policy fields

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `exit_type` | string / array | `"crash"` | Matched exit classification(s) |
| `exit_codes` | integer array | None | Optional; match specific exit codes only |
| `delay` | duration string | `"5s"` | Delay before restarting |
| `max_runs` | integer | None | Optional; maximum restarts allowed within `window` |
| `window` | duration string | None | Optional; sliding time window paired with `max_runs` |

### `backoff` policy fields

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `exit_type` | string / array | `"crash"` | Matched exit classification(s) |
| `exit_codes` | integer array | None | Optional; match specific exit codes only |
| `initial_delay` | duration string | `"5s"` | Initial delay after the first crash |
| `max_delay` | duration string | `"5m"` | Upper bound on backoff delay |
| `multiplier` | float | `2.0` | Delay multiplier across consecutive crashes |
| `reset_after` | duration string | `"10m"` | Reset backoff counter after running stably past this duration |
| `max_consecutive` | integer | None | Optional; maximum consecutive restarts |

### `custom` policy fields

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `condition` | string | Required | CEL boolean expression; rule matches when it evaluates to `true` |
| `delay` | duration string | `"5s"` | Delay before restarting |

#### CEL variables

The following read-only non-null variables are available inside `condition`:

| Variable | Type | Description |
| --- | --- | --- |
| `exit.type` | `string` | Exit classification: `"exit"`, `"crash"`, `"killed_by_kacco"`, or `"killed_by_user"` |
| `exit.code` | `int` | Shell-style exit code (`128 + signal` when terminated by a signal) |
| `exit.signal` | `int` | Terminating signal number (`0` when not terminated by a signal) |
| `exit.stop_requested` | `bool` | Whether a graceful stop was requested before exit |
| `run.uptime` | `duration` | Uptime of this run as a CEL Duration (comparable with `duration("60s")`) |
| `run.uptime_secs` | `int` | Uptime of this run in seconds |
| `run.attempt` | `int` | Current run generation (`1` on the initial launch exit) |
| `run.total_restarts` | `int` | Total automatic restarts during this managed run |
| `run.consecutive_crashes` | `int` | Consecutive crash count |
| `run.rcon_ever_connected` | `bool` | Whether RCON connected during this run (always `false` for Velocity nodes) |
| `now` | `timestamp` | Local timestamp with timezone at exit time (supports methods such as `now.getHours()`) |

Structure of the `crash` variable (populated for Minecraft crash reports; always empty values on Velocity nodes):

```ts
crash = {
  detected: false,
  count: 0,
  reports: [],
  parsed: false,
  type: "none",
  desc: "",
  path: "",
  error: "",
}
```

#### CEL history functions

| Function signature | Return type | Description |
| --- | --- | --- |
| `executed(rules, window)` | `int` | Count matches of the named rules within `window`; `rules = []` matches all rules, `window = ""` spans full history |
| `exits(types, window)` | `int` | Count exits matching the `exit_type` list within `window`; `types = []` matches all exits, `window = ""` spans full history |

Common CEL examples:

```cel
# Restart on crash if the proxy ran for at least 30 seconds and crashed at most 3 times in 10 minutes
exit.type == "crash" && run.uptime_secs >= 30 && exits(["crash"], "10m") <= 3

# Restart on unrequested crashes if this rule has fired fewer than 5 times in the last hour
!exit.stop_requested && exit.type == "crash" && executed(["custom-rule"], "1h") < 5
```

### Velocity exit classification and `exit_type`

| Exit outcome | `exit_type` value | Description |
| --- | --- | --- |
| Exit code `0` | `"exit"` | Normal shutdown (`shutdown`, `end`, or `mcpm node stop`) |
| Non-zero exit code or non-`SIGKILL` signal | `"crash"` | Abnormal termination or startup configuration error |
| `mcpm node kill` / `@kill` | `"killed_by_kacco"` | Force-terminated by mcpm (alias `"killed_by_mcpm"`) |
| External `SIGKILL` (signal `9`) | `"killed_by_user"` | Terminated externally (such as `kill -9` or OOM Killer) |
| Any exit | `"any"` | Matches all exit classifications above |

---

## Division of responsibilities with native Velocity files

- **Standalone nodes**: Velocity generates `velocity.toml` and `forwarding.secret` natively on first boot.
- **Cluster nodes**: During `launch` and `reload`, if `velocity.toml` does not exist yet and `[entry]` uses `type = "jar"`, mcpm extracts the default template from the JAR and synchronizes managed route keys and `[servers].try`. Velocity still generates `forwarding.secret` natively.
- **Read-only inspection**: `node info` reads a summary of `<workingDirectory>/velocity.toml` and checks whether `forwarding-secret-file` is present.
- **Port resolution**: When neither `proxy.port` nor CLI `--port` is set, `status` uses `bind` from `<workingDirectory>/velocity.toml` as the planned proxy port.
