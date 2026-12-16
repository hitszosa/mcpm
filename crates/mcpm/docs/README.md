# mcpm command documentation

mcpm manages Minecraft servers, Velocity proxy nodes, clients, mods, and caches.

[简体中文](../docs-zh/README.md)

## Entry points

| Executable | Scope | Example |
| --- | --- | --- |
| `mcpm`, `mcpm-server` | Server commands, `node` command family, and auto-routing (`info`, `config`, `launch`, `attach`, `status`, `reload`, `logs`, `exec`, `stop`, `kill`, `wait`) | `mcpm status` / `mcpm node new ./proxy` |
| `mcpmc`, `mcpm-client` | Local client command family | `mcpmc list` |
| `mcpm-tools` | Complete command tree (`server`, `node`, `client`, `mods`, `cache`, `crash-report`, `customize`, `debug`) | `mcpm-tools node info ./proxy` |
| `kaccod` | Remote execution and SSH multiplexing daemon | See [kaccod docs](../../kacco/kaccod/docs/README.md) |

## Documentation map

| Document | Scope |
| --- | --- |
| [Server commands](server/README.md) | Server creation, registration, configuration updates, operations, automation, [server mods](server/mods/README.md), and stash snapshots. |
| [Node commands (Velocity)](node/README.md) | Velocity proxy creation, manual/remote registration, `node.toml` configuration, `[cluster]` orchestration, live topology status, `reload`, operations, and top-level auto-routing. |
| [Mod commands](mods/README.md) | Standalone mod inspection (`list`, `info`, `deps`, `digest`), lifecycle (`enable`, `disable`, `remove`), dependency check and graph (`check`, `dep-graph`), caching, backups, and [remote mod sources](mods/source/README.md). |
| [Debug commands](debug/README.md) | Quick start (`hello`), terminal palette preview (`palette`), recursive command help (`all-help`), concurrency lock debugging (`lock`), and installation verification (`validate`). |
| [Legacy command reference](legacy/README.md) | Reference docs not yet migrated to the new layout (`client`, `cache`, `customize`, and others). |
| [kaccod](../../kacco/kaccod/docs/README.md) | Remote worker (`serve`) and local SSH connection multiplexer (`link`). |
| [Backend modules](../../kacco/kacco/docs/README.md) | Backend operations and workspace conventions (developer reference). |

> Run `mcpm-tools debug hello` for a concise quick start on server setup, migration, and launch.

## Common options

The following global options are accepted before or after a subcommand (`--ssh`, `--ssh-daemon`, and `--remote-logs` are available on the server and Tools entry points). Individual commands define which options and formats apply; check each page or `--help`.

| Option | Description |
| --- | --- |
| `--format <FORMAT>` | Select output mode: `tui`, `console`, `tsv`, or `json` (mutually exclusive with the shorthand flags below). |
| `--tui` | Alias for `--format tui`. |
| `--console` | Alias for `--format console`. |
| `--tsv` | Alias for `--format tsv`. |
| `--json` | Alias for `--format json`. |
| `--ssh <COMMAND>` | SSH connection command (for example `ssh -i key user@host`). Target paths are resolved on that host. |
| `--ssh-daemon <PATH>` | Remote `kaccod` path; requires `--ssh`. Defaults to the remote installation record, then `PATH`. |
| `--log-level <LEVEL>` | Diagnostic level on stderr: `off`, `error`, `warn`, `info`, `debug`, `trace`. Falls back to `MCPM_LOG_LEVEL`, then `warn`. |
| `--remote-logs` | Forward remote logs to local stderr (filtered by `--log-level`; remote errors are always shown). |
| `-h`, `--help` | Print command help. |
| `-V`, `--version` | Print short version (`-V`) or detailed build metadata (`--version`). |

Notes:

- **SSH requirements**: uses non-interactive key or `ssh-agent` authentication; accept unknown host keys manually first. Windows SSH hosts must use `cmd` as the default shell. Connection failure never falls back to local execution.
- **Diagnostics**: stderr logs prefix the source component before the severity (for example `[kacco-lib] INFO …`); local log files record full module paths. In `json` mode, default stderr logs are suppressed unless `--log-level`, `MCPM_LOG_LEVEL`, or `--remote-logs` is explicitly provided, keeping stderr JSON-clean.

## Output modes

mcpm supports four output modes — **TUI**, **Console**, **TSV**, and **JSON**. Each command exposes only the subset that fits its semantics (see individual command docs or `--help`):

| Mode | Flag | Behavior |
| --- | --- | --- |
| **TUI** | `--tui` / `--format tui` | Interactive local terminal interface for browsing, filtering, or live attachment. |
| **Console** | `--console` / `--format console` | Human-readable text with two automatic layouts: **Interactive** on a terminal (active theme colors, aligned summaries, decorative separators) and **Plain** on redirected stdout or `TERM=dumb` (no ANSI escapes, no decorative borders or width truncation, clean plain text for pipes and automation). |
| **TSV** | `--tsv` / `--format tsv` | Tabular query/list/check output: one record per line, tab-separated (`\t`), with embedded `\`, `\t`, `\n`, and `\r` escaped as literal `\\`, `\t`, `\n`, and `\r`. TSV-capable commands expose `-H`/`--headers` and `--columns <COLUMNS>` / `--column <COLUMN>` under `Output options` to emit headers (including on 0 rows) and select columns in canonical order. |
| **JSON** | `--json` / `--format json` | Direct JSON Object, JSON Array, or line-delimited NDJSON payload (no wrapper envelope), using `snake_case` keys with absent optional fields serialized as `null`. Supported by every command as an explicit opt-in. |

### Mode resolution priority

Output mode is resolved in the following order:

1. **CLI flags** (grouped under `Output options` in `--help`): `--format <FORMAT>`, `--tui`, `--console`, `--tsv`, or `--json` (mutually exclusive; passing more than one fails with exit code `2`).
2. **Environment variable**: `MCPM_FORMAT` (`tui`, `console`, `tsv`, or `json`, case-insensitive; invalid values fail with exit code `2`).
3. **Non-TTY configuration preference**: `[output] non_tty_format = "console" | "tsv" | "json"` in `~/.mcpm/frontend/cli.toml`. Applies **only** when stdout is redirected/piped and the command is a TSV-capable tabular command (non-TTY default `tsv`) whose supported formats include that value. Commands whose non-TTY default is `console` (write/control actions, streaming sessions, nested metadata, single-value or raw queries) are never overridden by `non_tty_format`.
4. **Automatic stdout TTY detection**:
   - When stdout is an interactive terminal, the command uses its TTY default (TUI-capable commands default to TUI and automatically degrade to Console if stderr is not a terminal or `TERM=dumb`).
   - When stdout is redirected or piped, the command uses its non-TTY default: **`tsv`** for TSV-capable tabular commands, and plain **`console`** for all other commands. No command defaults to `json` on non-TTY; request JSON explicitly with `--json`, `--format json`, `MCPM_FORMAT=json`, or `non_tty_format = "json"` (for tabular commands).

Strict checks:

- Explicitly requesting an unsupported format for a command fails immediately with exit code `2`.
- Explicitly requesting `--tui` (or `MCPM_FORMAT=tui`) when stdout or stderr is not a terminal, or when `TERM=dumb`, fails with exit code `2` instead of silently degrading.

### Colors, progress, and interactive prompts

- **Colors**: `stdout` is colored only in Console mode on an interactive terminal (`TERM != dumb`); `stderr` is colored in non-JSON modes on an interactive terminal (`TERM != dumb`). Setting `NO_COLOR` disables all ANSI colors.
- **Progress indicators**: progress bars and spinners render to `stderr` and clear on completion. They are enabled in Console mode and when stdout redirection automatically selects TSV while stderr is a terminal (`TERM != dumb`); they are disabled for explicit `--tsv`, all `json` output, TUI mode, redirected stderr, or `TERM=dumb`.
- **Interactive prompts**: confirmations (`Y/n`) run only in Console mode when stdin, stdout, and stderr are all terminals (interactive selectors also require `TERM != dumb`). Machine modes and non-interactive pipes never block on prompts; pass `--yes` or explicit arguments instead.

## Exit codes and error format

### Exit codes

| Code | Meaning | Typical causes |
| --- | --- | --- |
| `0` | Success | Command completed normally (including idempotent no-op updates). |
| `1` | Runtime / domain failure | Missing target, validation failure, incompatible instance state, I/O / network / SSH / remote error, or batch check findings. |
| `2` | Usage / mode error | Invalid CLI syntax, conflicting flags, unsupported output format, explicit `--tui` without an interactive terminal, or invalid `MCPM_FORMAT`. |
| `130` | Interrupted (`SIGINT`) | User pressed `Ctrl+C` during a blocking or streaming operation. |

> Commands that forward a child process exit code (such as `mcpmc launch`) preserve the child exit code directly.

### Error rendering

- **TUI / Console / TSV modes**: errors render to `stderr` as `error:` (or `remote error:`) followed by indented `caused by:` / `and:` lines and `Tip:` guidance.
- **JSON mode**: on command failure, `stdout` stays empty (0 bytes) and `stderr` receives a single compact JSON line with no ANSI escapes:

```json
{"error":{"remote":false,"message":"failed to update conf.toml","causes":["invalid conf.toml","jvm.gc.g1.regionSize requires jvm.gc.collector = \"g1\""],"branches":[],"tips":["Set `jvm.gc.collector=g1` together with G1 options."]}}
```

- `error.remote` (`bool`): whether the error originated on a remote host.
- `error.message` (`string`): top-level error summary.
- `error.causes` (`string[]`): ordered cause chain.
- `error.branches` (`object[]`): nested error branches for aggregated failures (recursively using the same error object structure).
- `error.tips` (`string[]`): plain-text recovery tips stripped of terminal styling.
- Batch validation and report commands embed per-item failures directly in their `stdout` report (keeping `stderr` empty in `json` mode) while exiting with code `1`.

## Execution model

```mermaid
flowchart LR
    subgraph local_host["Local machine"]
        cmd["mcpm command"] --> exe["Executor"]
        exe -->|"Local / Shallow"| local["Local Operation::run"]
        exe -->|"Remote Host"| link["kaccod link"]
        local --> localdata["Local registration / target data"]
    end
    subgraph remote_host["Remote host"]
        serve["kaccod serve"] --> remote["Remote Operation::run"]
        remote --> remotedata["Remote target data"]
    end
    link -->|"Reuse SSH connection"| serve
```

### Components

| Component | Responsibility |
| --- | --- |
| **mcpm** | Argument parsing, target selection, interaction, and terminal presentation. |
| **Operation** | Backend unit of work, classified as **Shallow** (local registration data only) or **Host** (target-host files and processes). |
| **Executor** | Runs locally or delegates to remote `kaccod` based on explicit `--ssh` or local workspace registration. |
| **kaccod link / serve** | Reuses one local SSH connection per target and runs multiple operations on the remote host. |

### Coverage

- **Runs on `Operation + Executor + kaccod`**: all remote/Host-capable commands, including all `server` and `node` commands, `mods`, `cache`, `crash-report`, and `debug lock`. Remote hosts only need `kaccod`.
- **Local-only commands**: `client` (`list`, `check`, `launch`), `customize`, and local `debug` utilities (`hello`, `palette`, `all-help`, `validate`) run purely locally and do not accept `--ssh`.

## Terms

| Term | Meaning |
| --- | --- |
| **Host** | Machine that holds the target files or runs the server/node (local machine or SSH remote). |
| **Server directory** | Directory containing Minecraft server files registered through `new` or `init`. |
| **Local Server** | Server workspace of type `"server"` (version 1 `"local"` and legacy directories without `.mcpm/mcpm.json` are also treated as Local Server). |
| **Velocity Node** | Proxy workspace of type `"node"` containing `.mcpm/node.json` and `node.toml`, managed through `mcpm node` or auto-routed top-level commands. |
| **Remote workspace** | Lightweight local directory storing `.mcpm/remote.json` (SSH connection and remote path); whether the remote target is a Server or Node is resolved on the remote Host. |
| **Registration** | Workspace type (`.mcpm/mcpm.json` v2: `"server"`, `"node"`, or `"remote"`), remote connection (`.mcpm/remote.json`), and domain identity (`.mcpm/server.json` or `.mcpm/node.json`). |
| **Loader** | Server mod loader (`fabric`, `forge`, `neoforge`) or standalone plugin core (`paper`, `purpur`, `folia`, `leaves`); `vanilla` denotes an unmodded server. |
| **kaccod / link** | Remote worker (`kaccod serve`) and local SSH connection multiplexer (`kaccod link`). |
