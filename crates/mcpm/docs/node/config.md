# `node.toml` configuration reference

`node.toml` is the single mcpm-managed configuration file for a local Velocity node workspace. It defines the Java runtime, launch entry, process working directory and environment, Netty/JVM flags, optional `[authlib-injector]` authentication, per-launch Velocity CLI overrides, conditional auto-restart rules, and optional `[cluster]` orchestration.

[简体中文](../../docs-zh/node/config.md)

## Complete template

`mcpm node new` writes a commented `node.toml` with only `version = 1` and `[entry]` active. Commented or omitted optional settings never produce implicit JVM or proxy arguments.

```toml
# Optional. Node configuration format version; omitted means 1.
version = 1

[java]                                # Optional table.
# executable = "java"                 # Omit to use Host default / PATH; relative paths resolve from node root.
                                      # Velocity 4.x requires Java 21+.

[entry]                               # Required table.
type = "jar"                          # "jar", "class", or "module".
path = "velocity.jar"                 # Resolved from workingDirectory (default ".").

[process]                             # Optional process environment & working directory.
# workingDirectory = "."              # Must be relative to the node workspace root.
# environment = { TZ = "Asia/Shanghai" }

[jvm]                                 # Optional flat JVM settings tailored for Netty proxy workloads.
# initialHeap = "512M"                # Emits -Xms
# maximumHeap = "1G"                  # Emits -Xmx
# maxDirectMemory = "512M"            # Emits -XX:MaxDirectMemorySize (Netty off-heap packet buffer limit)
# collector = "g1"                    # Optional: serial, parallel, g1, zgc, shenandoah, or epsilon
# alwaysPreTouch = true               # Emits +/-AlwaysPreTouch
extraArguments = [                    # Appended in order after structured JVM flags.
    # PaperMC recommended Velocity G1GC flags (uncomment with collector = "g1"):
    # "-XX:G1HeapRegionSize=4M",
    # "-XX:+UnlockExperimentalVMOptions",
    # "-XX:+ParallelRefProcEnabled",
    # "-XX:MaxInlineLevel=15",
]

# [authlib-injector]                    # Optional table. Enabling it requires apiUrl.
# apiUrl = "https://example.com/api/yggdrasil/" # Authentication API URL.
# jar = ""                              # Omit or leave empty for kacco-managed <meta-dir>/authlib-injector/authlib-injector.jar.
                                      # A nonempty path uses your JAR without hash verification or automatic replacement.
                                      # Relative JAR paths resolve from the node root, regardless of Java working directory.
# noLogFile = true                      # Console logging only; false or omission emits no property.
# mojangNamespace = "default"           # default, enabled, disabled; default delegates to the agent.
# mojangProxy = "socks://127.0.0.1:1080" # Proxy for the Mojang namespace feature only.
# legacySkinPolyfill = "default"        # default, enabled, disabled.
# debug = []                            # Options: verbose, authlib, dumpClass, printUntransformed; joined with commas.
# ignoredPackages = []                  # Additional Java package prefixes; joined with commas.
# disableHttpd = true                   # Disables built-in HTTP; affects Mojang namespace and legacy skin API support.
# httpdPort = 0                         # Integer, 0..65535; 0 selects a random port.
# noShowServerName = true               # Hides authentication server name on the Minecraft main screen.
# mojangAntiFeatures = "default"        # default, enabled, disabled.
# profileKey = "default"                # default, enabled, disabled; requires authentication server support.
# usernameCheck = "default"             # default, enabled, disabled; enabled can reject non-English usernames.

[proxy]                               # Optional per-launch CLI overrides (never modifies velocity.toml).
# port = 25577                        # Integer 1..=65535; emits --port <PORT> to override `bind` port for this run.
extraArguments = []                   # Additional Velocity CLI arguments appended after generated options.

# Conditional auto-restart rules ([[restart_on]]).
# Omit all [[restart_on]] blocks to disable auto-restart.
# Valid Velocity exit_type matchers: "crash" (default), "exit", "killed_by_user", "killed_by_kacco", "any".

# [[restart_on]]
# name = "crash-backoff"
# type = "backoff"
# exit_type = "crash"
# initial_delay = "3s"
# max_delay = "2m"
# multiplier = 2.0
# reset_after = "5m"
# max_consecutive = 5

# Optional Velocity cluster management ([cluster] and [cluster.servers]).
# Omit [cluster] to run this node as a standalone Velocity proxy.
#
# [cluster]
# portRange = "30000-31000"             # Port pool for managed servers with port = "auto"
# autoStart = true                      # Default true: launch stopped managed servers automatically
# onStop = "owned"                      # Default "owned": "keep" | "owned" | "always"
# host = "127.0.0.1"                    # Default host written to velocity.toml [servers]
# try = ["lobby"]                       # Optional connection fallback order
#
# [cluster.servers]
# lobby  = { path = "../lobby", port = "inherit" }
# game   = { path = "../game", port = "auto" }
# legacy = { address = "192.168.1.20:25565" }
```

Unknown fields are rejected at validation time.

## Schema reference

### Top-level & `[java]`

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `version` | integer | No | Configuration schema version. Must be `1` (defaults to `1` when omitted). |
| `java.executable` | string | No | Java binary name (resolved via `PATH` after applying `process.environment`), absolute path, or relative path from the node root. Omit to use the Host default. Velocity 4.x requires Java 21+. |

### `[entry]`

Required table selecting how Java launches Velocity:

| `type` | Required keys | Optional keys | Description |
| --- | --- | --- | --- |
| `"jar"` | `path` | — | Launches `-jar <path>`, resolved relative to `process.workingDirectory`. |
| `"class"` | `mainClass` | — | Launches `<mainClass>` directly (supply `-cp` / `--class-path` in `jvm.extraArguments`). |
| `"module"` | `module` | `mainClass` | Launches `-m <module>` or `-m <module>/<mainClass>`. |

Live Java `@argfile` references in `[entry]` are rejected unless `--disable-@files` is included in `jvm.extraArguments`.

### `[process]`

| Key | Type | Required | Description |
| --- | --- | --- | --- |
| `process.workingDirectory` | string | No | Java working directory, relative to the node workspace root. Defaults to `.`. Native `velocity.toml` is resolved here. |
| `process.environment` | table (`string -> string`) | No | Explicit environment variable overrides merged into the Java process environment. Keys must be non-empty and contain no `=`. |

### `[jvm]`

Flat JVM table tuned for Netty proxy workloads. Structured flags are emitted in the order listed below, followed by `jvm.extraArguments` verbatim (no shell expansion):

| Key | Type | Generated flag | Notes |
| --- | --- | --- | --- |
| `jvm.initialHeap` | string | `-Xms<VALUE>` | Initial heap size (for example `"512M"`). |
| `jvm.maximumHeap` | string | `-Xmx<VALUE>` | Maximum heap size (for example `"1G"`). |
| `jvm.maxDirectMemory` | string | `-XX:MaxDirectMemorySize=<VALUE>` | Caps Netty off-heap packet buffer memory. |
| `jvm.collector` | string | `-XX:+Use<GC>` | One of `serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`. |
| `jvm.alwaysPreTouch` | boolean | `-XX:+AlwaysPreTouch` / `-XX:-AlwaysPreTouch` | Pre-touches heap pages at startup when `true`. |
| `jvm.extraArguments` | array of strings | Appended verbatim | Each element is one argv item. |

### `[authlib-injector]`

Optional table for third-party Yggdrasil authentication via `authlib-injector`. Its generated `-javaagent` and `-Dauthlibinjector.*` flags are appended after `jvm.extraArguments`.

| Key | Type | Description |
| --- | --- | --- |
| `authlib-injector.apiUrl` | string (required when table is present) | Authentication API URL. |
| `authlib-injector.jar` | string | Omit or leave empty for a kacco-managed JAR at `.mcpm/authlib-injector/authlib-injector.jar` (verified by SHA-256 and downloaded/repaired on launch). A nonempty path uses your own JAR relative to the node root (regardless of `process.workingDirectory`) without digest verification or replacement. |
| `authlib-injector.noLogFile` | boolean | `true` emits `-Dauthlibinjector.noLogFile`; `false` or omission emits nothing. |
| `authlib-injector.mojangNamespace` | string | `default`, `enabled`, or `disabled`. |
| `authlib-injector.mojangProxy` | string | Proxy URL for the Mojang namespace feature only. |
| `authlib-injector.legacySkinPolyfill` | string | `default`, `enabled`, or `disabled`. |
| `authlib-injector.debug` | array of strings | Comma-joined options (for example `["verbose", "authlib"]`). |
| `authlib-injector.ignoredPackages` | array of strings | Comma-joined Java package prefixes. |
| `authlib-injector.disableHttpd` | boolean | `true` emits `-Dauthlibinjector.disableHttpd`. |
| `authlib-injector.httpdPort` | integer (`0`–`65535`) | Built-in HTTP port (`0` selects a random port). |
| `authlib-injector.noShowServerName` | boolean | `true` emits `-Dauthlibinjector.noShowServerName`. |
| `authlib-injector.mojangAntiFeatures` | string | `default`, `enabled`, or `disabled`. |
| `authlib-injector.profileKey` | string | `default`, `enabled`, or `disabled`. |
| `authlib-injector.usernameCheck` | string | `default`, `enabled`, or `disabled`. |

Validation rules:

- Enabling `[authlib-injector]` requires a non-empty `apiUrl`.
- Configuring the same `-Dauthlibinjector.<key>` property or a duplicate `authlib-injector` `-javaagent:` in `jvm.extraArguments` is rejected before launching or downloading.
- mcpm does not check `apiUrl` connectivity and does not modify `velocity.toml` (such as `online-mode`).

### `[proxy]`

Per-launch Velocity CLI options. Settings here apply to the Java command line only and never edit `velocity.toml`:

| Key | Type | Generated arguments | Notes |
| --- | --- | --- | --- |
| `proxy.port` | integer (`1`–`65535`) | `--port <PORT>` | Overrides the `bind` port in `velocity.toml` for this launch. |
| `proxy.extraArguments` | array of strings | Appended verbatim | Additional Velocity options (for example `["--haproxy-protocol"]`), appended after `--port`. |

### `[cluster]` and `[cluster.servers]`

Optional declarative cluster topology managed on the same Host. Omit `[cluster]` to run Velocity standalone.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `cluster.portRange` | string | None | Comma-separated single ports and closed ranges (for example `"30000,30002,30010-30100"`), deduplicated and merged into an ordered port pool for `port = "auto"`. Required when any server uses `port = "auto"` without its own `portRange`. |
| `cluster.autoStart` | boolean | `true` | Default behavior for stopped managed children: `true` starts them automatically; `false` only reuses already-running children. |
| `cluster.onStop` | string | `"owned"` | Default shutdown policy when this Velocity node stops gracefully: `"keep"`, `"owned"`, or `"always"`. |
| `cluster.host` | string | `"127.0.0.1"` | Default host written into `velocity.toml` `[servers]` for managed children (IPv6 literals are bracketed automatically). |
| `cluster.try` | array of strings | None | Optional `[servers].try` fallback order; every entry must exist in `[cluster.servers]`. When omitted, preserves any existing `velocity.toml` `try` order (filtered to existing routes). |

Each entry under `[cluster.servers]` is keyed by its Velocity route name and takes one of two forms:

- **Managed local workspace** (Minecraft Server or nested Velocity Node on the same Host; Remote workspaces are rejected):
  - `path` (required): workspace path, resolved relative to this node root when relative.
  - `port` (required, no implicit default): `"inherit"` (reuse running port or launch with the child's static configured port), `"auto"` (reuse running port or pick an unused port from `portRange`), or an explicit integer `1`–`65535` (require or launch on that exact port).
  - Optional per-server overrides: `autoStart`, `onStop`, `host`, `portRange`.
- **External endpoint** (unmanaged network target; never started, allocated a port, or stopped):
  - `address` (required): `host:port` (or `[ipv6]:port`) written directly to `velocity.toml` `[servers]`.

Validation rules:

- Route keys cannot be empty, cannot be reserved names `try` or `root` (case-insensitive), and cannot collide with another key differing only by ASCII case.
- Multiple keys in the same `[cluster.servers]` pointing to the same canonical workspace path must declare the same effective `port`, `onStop`, and (when `port = "auto"`) `portRange` policy.
- `onStop` policies apply only on graceful shutdown (`mcpm stop`, `@stop`, `Ctrl+C`, or canceling a pending restart):
  - `"keep"`: leave the child untouched.
  - `"owned"`: gracefully stop the child only if this Velocity run spawned it.
  - `"always"`: gracefully stop the child whenever it is running, regardless of who started it.
  - `mcpm kill`, crashes, and `[[restart_on]]` respawns never stop cluster children.

## CLI shortcuts & overrides

Every structured field under `[java]`, `[jvm]`, `[authlib-injector]`, and `[proxy]` can be overridden temporarily on [`launch`](operations.md#mcpm-node-launch) with `-O KEY=VALUE` or written into a template on [`node init`](setup.md#mcpm-node-init) with `-c KEY=VALUE`. Common fields also provide shortcut options:

| CLI option | `node.toml` field(s) | Behavior |
| --- | --- | --- |
| `-j`, `--java <EXECUTABLE>` | `java.executable` | Sets the Java executable. |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | `jvm.initialHeap` / `jvm.maximumHeap` | Sets `jvm.maximumHeap`; with `INITIAL:MAXIMUM`, sets both. |
| `-G`, `--gc <COLLECTOR>` | `jvm.collector` | Sets the garbage collector (`serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`). |
| `-E`, `--extra <ARGUMENT>` | `jvm.extraArguments` | Appends one literal JVM argument after any `-O` list operations. |
| `-A`, `--auth <API_URL>` | `authlib-injector.apiUrl` | Sets the `authlib-injector` authentication API URL. |
| `-p`, `--port <PORT>` | `proxy.port` | Sets the Velocity `--port` override (`1`–`65535`). |
| `-O`, `--override <KEY=VALUE>` | Any field in `[java]`, `[jvm]`, `[authlib-injector]`, `[proxy]` | `=` sets a scalar or appends to a list; `+=` / `+` appends to a list; `:=` replaces or clears a list. |

A scalar field may be set only once per invocation across shortcuts and `-O`.

## Conditional auto-restart (`[[restart_on]]`)

Omit all `[[restart_on]]` blocks to disable auto-restart. When configured, rules are evaluated top to bottom after Java exits, and the first matching rule decides whether to `restart` (default) or `stop`.

### Supported strategies

| `type` | Key fields | Behavior |
| --- | --- | --- |
| `"simple"` | `exit_type`, `exit_codes`, `max_runs`, `window`, `delay`, `action` | Fixed delay (`5s` default) with optional sliding-window restart budget. |
| `"backoff"` | `exit_type`, `exit_codes`, `initial_delay`, `max_delay`, `multiplier`, `reset_after`, `max_consecutive`, `action` | Exponentially increases delay across consecutive crashes and resets once uptime reaches `reset_after`. |
| `"custom"` | `condition` (CEL boolean expression), `delay`, `action` | Evaluates a CEL expression against the exit event and restart history. |

Each rule accepts an optional unique `name` (defaults to `#1`, `#2`, ...) and `action` (`"restart"` or `"stop"`).

### Velocity exit classification & valid `exit_type` matchers

Velocity exits are classified strictly from process termination status:

| Exit outcome | Classification (`exit_type`) | Meaning |
| --- | --- | --- |
| Exit code `0` | `"exit"` | Normal shutdown (for example via `shutdown`, `end`, or `mcpm stop`). |
| Non-zero exit code or non-`SIGKILL` signal | `"crash"` | Unexpected termination or startup configuration error. |
| Force-killed via `mcpm kill` / `@kill` | `"killed_by_kacco"` (alias: `"killed_by_mcpm"`) | Terminated explicitly by mcpm. |
| External `SIGKILL` (signal `9`) | `"killed_by_user"` | Killed externally (such as `kill -9` or OS OOM killer). |

Valid `exit_type` matchers in `node.toml` (single string or array, defaulting to `"crash"`):

- `"crash"`
- `"exit"`
- `"killed_by_user"`
- `"killed_by_kacco"` (alias `"killed_by_mcpm"`)
- `"any"`

Minecraft crash-report matchers (`"watchdog"` and `"other_crash"`) are rejected during `node.toml` validation.

## Relationship with native Velocity files

mcpm manages `node.toml` and `.mcpm/node.json`, while Velocity owns its native runtime configuration:

- **Standalone nodes (`[cluster]` omitted)**: `mcpm node new`, `mcpm node init`, and `launch` never create or edit `velocity.toml` or `forwarding.secret`. Velocity generates them automatically on its first launch using its own current `config-version`.
- **Cluster nodes (`[cluster]` configured)**: during `launch` and `reload`, if `velocity.toml` does not exist yet and `[entry]` is `type = "jar"`, mcpm extracts `default-velocity.toml` from the JAR (clearing sample `[servers]` and `[forced-hosts]` entries) as the initial document. mcpm updates only the route keys it tracks in `.mcpm/cluster-routes.json`, rejects case-insensitive collisions with hand-written `[servers]` keys, and filters `[servers].try` so every listed key exists in `[servers]`. `forwarding.secret` is still generated natively by Velocity.
- **Read-only inspection**: `node info` reads `<workingDirectory>/velocity.toml` fault-tolerantly to display `bind`, `player-info-forwarding-mode`, `[servers]` names, `try` order, and whether `forwarding-secret-file` (defaulting to `forwarding.secret`) exists inside the workspace root (`present`, `missing`, or `outside workspace`; Raw: `outside_workspace`). Secret file contents are never read or displayed. When `[cluster]` is configured, Console `info` also summarizes the static cluster defaults and declared servers.
- **Fallback port for `status`**: when neither `proxy.port` nor `proxy.extraArguments` specifies a port, `status` reads `bind` from `<workingDirectory>/velocity.toml` as the planned proxy port.
- **Launch overrides stay transient**: `proxy.port` and `-p` pass `--port <PORT>` on the Java command line without modifying `velocity.toml`.
