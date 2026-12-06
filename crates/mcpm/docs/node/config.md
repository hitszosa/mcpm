# `node.toml` configuration reference

`node.toml` is the single mcpm-managed configuration file for a local Velocity node workspace. It defines the Java runtime, launch entry, process working directory and environment, Netty/JVM flags, per-launch Velocity CLI overrides, and conditional auto-restart rules.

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

### `[proxy]`

Per-launch Velocity CLI options. Settings here apply to the Java command line only and never edit `velocity.toml`:

| Key | Type | Generated arguments | Notes |
| --- | --- | --- | --- |
| `proxy.port` | integer (`1`–`65535`) | `--port <PORT>` | Overrides the `bind` port in `velocity.toml` for this launch. |
| `proxy.extraArguments` | array of strings | Appended verbatim | Additional Velocity options (for example `["--haproxy-protocol"]`), appended after `--port`. |

## CLI shortcuts & overrides

Every structured field under `[java]`, `[jvm]`, and `[proxy]` can be overridden temporarily on [`launch`](operations.md#mcpm-node-launch) with `-O KEY=VALUE` or written into a template on [`node init`](setup.md#mcpm-node-init) with `-c KEY=VALUE`. Common fields also provide shortcut options:

| CLI option | `node.toml` field(s) | Behavior |
| --- | --- | --- |
| `-j`, `--java <EXECUTABLE>` | `java.executable` | Sets the Java executable. |
| `-m`, `--memory <[INITIAL:]MAXIMUM>` | `jvm.initialHeap` / `jvm.maximumHeap` | Sets `jvm.maximumHeap`; with `INITIAL:MAXIMUM`, sets both. |
| `-G`, `--gc <COLLECTOR>` | `jvm.collector` | Sets the garbage collector (`serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`). |
| `-E`, `--extra <ARGUMENT>` | `jvm.extraArguments` | Appends one literal JVM argument after any `-O` list operations. |
| `-p`, `--port <PORT>` | `proxy.port` | Sets the Velocity `--port` override (`1`–`65535`). |
| `-O`, `--override <KEY=VALUE>` | Any field in `[java]`, `[jvm]`, `[proxy]` | `=` sets a scalar or appends to a list; `+=` / `+` appends to a list; `:=` replaces or clears a list. |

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

- **No synthesis of `velocity.toml` or `forwarding.secret`**: `mcpm node new` and `mcpm node init` never create or edit `velocity.toml` or `forwarding.secret`. Velocity generates them automatically on its first launch using its own current `config-version`.
- **Read-only inspection**: `node info` reads `<workingDirectory>/velocity.toml` fault-tolerantly to display `bind`, `player-info-forwarding-mode`, `[servers]` names, `try` order, and whether `forwarding-secret-file` (defaulting to `forwarding.secret`) exists inside the workspace root (`present`, `missing`, or `outside workspace`; Raw: `outside_workspace`). Secret file contents are never read or displayed.
- **Fallback port for `status`**: when neither `proxy.port` nor `proxy.extraArguments` specifies a port, `status` reads `bind` from `<workingDirectory>/velocity.toml` as the planned proxy port.
- **Launch overrides stay transient**: `proxy.port` and `-p` pass `--port <PORT>` on the Java command line without modifying `velocity.toml`.
