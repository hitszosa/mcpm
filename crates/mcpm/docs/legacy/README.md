> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# mcpm command reference

The executables share one implementation and configuration:

| Executable | Commands |
| --- | --- |
| `mcpm`, `mcpm-server` | Server commands (`new`, `init`, `info`, `config`, `launch`, `attach`, `status`, `reload`, `logs`, `exec`, `stop`, `kill`, `wait`, `add-loader`, `mods`, `stash`), `node`, `crash-report`, `debug` |
| `mcpmc`, `mcpm-client` | `list`, `check`, `launch` |
| `mcpm-tools` | `cache`, `crash-report`, `customize`, `debug`, `mods`, `server`, `node`, `client` |

Each long name has the same behavior as its short name; help uses the selected name. Tools exposes the complete command tree including server, node, and client command roots. All remote-capable commands (`server`, `node`, `mods`, `cache`, `crash-report`, and `debug lock`) run over reusable `kaccod` links.

Inspection commands read mod archives without modifying them. `mcpm-tools mods cache` explicitly stores files and metadata, with optional hard-link protection. Graph snapshots can be written to a separate file.

[Client list](client/list.md) · [client check](client/check.md) · [client launch](client/launch.md)

[Server init](../server/basics.md#mcpm-init) · [server info](../server/basics.md#mcpm-info) · [server mods](../server/mods.md) · [server mod sources](../server/mods-source.md)

[Mod commands](../mods/README.md): [list](../mods/list.md) · [info](../mods/info.md) · [cache](../mods/cache.md) · [deps](../mods/deps.md) · [dep-graph](../mods/dep-graph.md)

[Customize presentation](customize.md) · [Crash report](#crash-report-info) · [Debug commands](#debug-commands) ([palette](debug/palette.md) · [all-help](../debug/all-help.md))

[Remote execution and legacy sessions](remote.md)

[Mod cache management](cache.md) · [Mod file backups](../mods/backup.md)

[简体中文](../../docs-zh/legacy/README.md)

## Quick start

```sh
mcpmc list "$HOME/Downloads/.minecraft"
mcpmc launch 1.18.1 --directory "$HOME/Downloads/.minecraft" --java /path/to/java
mcpm-tools mods list
mcpm-tools mods list mods/ example.jar other-mods/
mcpm-tools mods info example.jar another.jar.disabled
mcpm-tools mods deps example.jar --loader fabric
mcpm-tools mods list mods/ --tsv -C MF > mods.tsv
```

Build all executables with `cargo build --manifest-path crates/mcpm/Cargo.toml --release --bins`.
`cargo run --manifest-path crates/mcpm/Cargo.toml -- info` starts `mcpm` by default.
Select another executable with `--bin`, for example:

```sh
cargo run --manifest-path crates/mcpm/Cargo.toml --bin mcpmc -- list
cargo run --manifest-path crates/mcpm/Cargo.toml --bin mcpm-tools -- mods list
```

## Global options

`--ssh`, `--ssh-daemon`, and `--remote-logs` are global options in server and tools executables. Explicit `--ssh` always takes precedence over workspace registration. All remote-capable commands run through reusable `kaccod` links. See [Remote execution](remote.md).

```text
mcpm-tools [OPTIONS] <COMMAND>
```

| Option | Description |
| --- | --- |
| `--format <tui\|console\|tsv\|json>` | Select output format (under `Output options`), with mutually exclusive aliases `--tui`, `--console`, `--tsv`, `--json`. |
| `--log-level LEVEL` | Diagnostic logging on stderr: off, error, warn (default), info, debug, trace. Available before or after subcommands. |
| `--remote-logs` | Show remote logs on stderr, filtered by `--log-level`; hidden by default. Remote errors are always shown. |
| `-h`, `--help` | Show help for the current command. |
| `-V` | Show the executable version at the top level. |
| `--version` | Show the version, build identity (`official` / `unofficial`), build profile, Git commit ID, and build-time contributors (commit counts, names, and email addresses); mark the relevant information as unavailable if Git metadata could not be read. |

The detailed output shows the full commit ID. Staged or unstaged changes to tracked files append ` + modified`; untracked files do not count. This information is captured at build time and does not depend on the runtime directory.

Unofficial versions append `+<first six commit characters>`, or `+<first six commit characters>.modified` when tracked files have changes. If Git metadata is unavailable, they append `+unknown`. Both `-V` and `--version` use this version; official builds retain the Cargo package version.

Unofficial release-profile builds print a startup warning on stderr when executing commands: the program may be a third-party build or contain changes that have not been officially released. The warning does not change command results or exit status; it is suppressed in `json` mode to keep `stderr` pure JSON (in other modes `--log-level off` does not hide it). Debug builds omit the startup warning; `-V` prints only the executable name and version.

Global output format options can appear before or after subcommands:

```sh
mcpm-tools --tsv mods deps example.jar
mcpm-tools mods list mods/ --json
```

Use command-specific help to see the accepted arguments:

```sh
mcpm --help
mcpmc list --help
mcpmc check --help
mcpmc launch --help
mcpm-tools mods list --help
mcpm-tools mods info --help
mcpm-tools mods cache --help
mcpm-tools mods deps --help
mcpm-tools mods dep-graph build --help
mcpm-tools mods dep-graph stats --help
mcpm-tools mods dep-graph view --help
```

## Crash report info

`crash-report info <FILE>` (available on `mcpm`, `mcpm-server`, and `mcpm-tools`; supports `--ssh`) parses a Minecraft crash report header and extracts crash type, timestamp, and description.

```sh
mcpm crash-report info ./crash-reports/crash-2026-05-01_14.30.00-server.txt
mcpm crash-report info --tsv -H --columns type,time,description,path ./crash-reports/crash.txt
mcpm crash-report info --json ./crash-reports/crash.txt
```

- **Modes**: `console`, `tsv`, `json` | TTY default: `console` | non-TTY default: `tsv` (affected by `cli.toml` `[output] non_tty_format`). Requesting `--tui` exits with status `2`.
- **Console**: `Interactive` prints colored `Crash Report at <path>` with `Type`, `Time`, and `Description` (missing values shown muted as `unknown`); `Plain` emits the same lines without ANSI escapes or truncation.
- **TSV** (`Output options`: `-H`/`--headers`, `--columns`, `--column`):
  - Default columns (3): `type`, `time`, `description`
  - All available columns (4, canonical order): `type`, `time`, `description`, `path`
  - `type` is `watchdog`, `others`, or `unknown`; `time` is `YYYY-MM-DD HH:MM:SS` (with fractional seconds when non-zero) or empty string; missing `description` is empty string.
- **JSON** (`--json`): top-level JSON **Object** (`time` uses ISO 8601 local time `YYYY-MM-DDTHH:MM:SS[.fff]` or `null`; `description` is `string | null`):
  ```json
  {"path":"./crash-reports/crash-2026-05-01_14.30.00-server.txt","type":"watchdog","time":"2026-05-01T14:30:00","description":"Watching Server"}
  ```
- **Exit codes**: `0` on success; `1` if the file is missing, invalid, or SSH fails; `2` on usage errors or `--tui`.

## Debug commands

Available on `mcpm`, `mcpm-server`, and `mcpm-tools`. Only `debug lock` accepts `--ssh`; all other `debug` subcommands run purely locally and reject `--ssh` with exit status `1`.

| Command | Supported modes | Terminal default (TTY) | Redirected default (non-TTY) | Affected by `cli.toml` `non_tty_format` | JSON top-level shape |
| --- | --- | --- | --- | --- | --- |
| `debug hello` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `debug palette` | `tui`, `console`, `json` | `tui` | `console` (Plain) | No | Object |
| `debug all-help` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `debug lock server` | `console`, `json` | `console` | `console` (Plain) | No | NDJSON |
| `debug validate` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Object |

- **`debug hello`**: prints the installed version and server quick-start guide (`Console`, `JSON`; no `TSV`). JSON Object fields: `message`, `version`, `channel`, `profile`, `commit`, `unofficial` (`boolean`), `executables` (`{server, tools, client}`), and `quick_start` (`[{title, command, notes}]`).
- **`debug palette`**: previews 17 terminal colors and active theme roles (`TUI`, `Console`, `JSON`; no `TSV`). See [Debug palette](debug/palette.md).
- **`debug all-help`**: recursively exports long help for the current executable's command tree (`Console`, `JSON`; no `TSV`). See [`debug all-help`](../debug/all-help.md).
- **`debug lock server <SERVER> --name <server|running> --type <shared|exclusive>`**: acquires and holds a local or remote (`--ssh`) server OS file lock until `Ctrl+C` (`Console`, `JSON`; no `TSV`).
  - `Console`: flushes acquisition and release lines immediately (`Interactive` shows `Press Ctrl+C to release`; `Plain` omits the prompt line).
  - `JSON` (`--json`): emits a **two-stage NDJSON** event stream flushed after each line:
    ```json
    {"event":"acquired","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
    {"event":"released","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
    ```
  - Exit status: `0` after normal `Ctrl+C` release (`stderr` 0 bytes in `--json`); `1` if the lock cannot be acquired, a `shared` lock file is missing, or SSH/stream fails; `2` on `--tsv` or `--tui`.
- **`debug validate [--exact]`**: verifies the running release installation (`<installation>/bin/<executable>` + `<installation>/manifest.json`) and SHA-256 digests of all listed files; `--exact` also rejects unlisted entries in `bin/` (`Console`, `TSV`, `JSON`).
  - `Console`: prints per-file `ok` / `failed` / `extra` lines and a trailing summary (`Plain` prints ANSI-free `<status> <path>[: <error>]` and `summary: valid=... root=... exact=... checked=... failed=... extra=...`).
  - `TSV` (`Output options`: `-H`/`--headers`, `--columns`, `--column`): 4 default columns `file`, `status` (`ok` / `failed` / `extra`), `sha256` (empty for `extra`), `error` (empty for `ok`).
  - `JSON` (`--json`): top-level Object `{valid, root, exact, checked, failed, extra: string[], files: [{path, sha256, status: "ok" | "failed", error: string | null}]}`.
  - Exit status and `stderr`: `0` when valid (`stderr` 0 bytes). When file validation fails or `--exact` finds extra files, the complete report is written to `stdout`, **`stderr` stays 0 bytes**, and the process exits with status `1`. Fatal/precondition errors (non-standard installation, missing/invalid `manifest.json`) leave `stdout` at 0 bytes, write the error to `stderr`, and exit `1`. `--tui` exits `2`.

## Terminal output

For terminal stdout, `list` aligns and wraps columns to the terminal width.
Key browsing content uses bold primary color; secondary content uses the secondary color.
Paths and descriptions use dim white. Warning, success and error use bright yellow,
green and red. Loaders use configured colors. See [`mcpm-tools customize`](customize.md).
Dependency labels use bold white for `required`, secondary color for `recommended`,
white for `suggested`, dim white for `optional`, error color for `breaks`, and warning color for `conflicts`.

`list` and `info` print an ignored-file hint after a blank line when loader
filtering skips files. `list --expanded` also lists the skipped filenames.
These hints appear only in `Console` mode and are hidden in `TSV` / `JSON` modes.

All commands and diagnostics share the four-state output model (`tui`, `console`, `tsv`, `json`); see [README](../README.md):
- Requesting a format unsupported by the command exits immediately with status `2`.
- When `stdout` is redirected (non-TTY), TSV-capable commands default to `tsv`, while commands without TSV support default to ANSI-free plain `console` (never `json`).
- `TSV` emits unaligned, unwrapped, tab-separated rows. Every TSV-capable command exposes `-H`/`--headers` and `--columns`/`--column` under `Output options`, and escapes `\`, `\t`, `\n`, and `\r`.
- `JSON` emits direct envelope-free Objects, Arrays, or NDJSON on `stdout`; on fatal command failure, `stdout` stays 0 bytes and `stderr` emits a single-line compact `{"error": ...}` JSON object.
- Client commands require explicit version IDs (or `check --all`) in non-interactive or machine output modes.

Setting `NO_COLOR` disables colors while retaining terminal layout and hints:

```sh
NO_COLOR=1 mcpm-tools mods list mods/
```

## Exit status

| Status | Meaning |
| --- | --- |
| `0` | Completed successfully, including empty results or files skipped by loader filtering. Help and version requests also succeed. |
| `1` | An operational or validation error occurred, such as an invalid path, unreadable archive, failed identification, failed check, or output failure. |
| `2` | Command-line parsing or output-mode usage error, such as an unknown option, conflicting flags, unsupported format, `--tui` without an interactive terminal, or invalid `MCPM_FORMAT`. |
| `130` | Interrupted by `Ctrl+C` (`SIGINT`). |

## Diagnostic logging

`--log-level` configures stderr logging through `tracing-subscriber`. Default `warn` keeps
ordinary successful operations quiet. Use `info` for current steps and important
events such as game process startup and exit. Routine completion, session cleanup,
transfer statistics, selected libraries, paths and the final redacted Java argument list use `debug`,
and `trace` for individual native entries and required-file inspections.

```sh
mcpmc --log-level info launch 1.18.1 --no-logging-config
mcpmc launch 1.18.1 --no-logging-config --log-level debug
```

Logs use stderr and cooperate with progress bars. Colors follow stderr terminal state,
`NO_COLOR`, and the active output format (in `json` mode, non-explicit logs are suppressed and ANSI colors are disabled). Log filtering does not hide normal command results or
operational error diagnostics and does not filter the game's stdout/stderr.
Each run also creates `~/.mcpm/logs/YYYY-MM-DD/HH-MM-SS.nnnnnnnnn.log`, using
the local process start date and time with Windows-compatible filenames. The
same file remains open across midnight. A UUID suffix resolves simultaneous-start
filename collisions without overwriting existing logs. File logging records through `debug`
(error, warn, info, debug), independently of `--log-level`, including when it is
`off`. Files include timestamps, module targets and error chains, without colors.
Remote logs are hidden on stderr by default. Enable the global `--remote-logs`
option to display them; remote logs also follow `--log-level`. Operational errors
from remote commands always appear as `remote error:`, independently of both
options. File logging and failure exit statuses are unaffected.
Remote processes write logs under the remote user's home directory as well.
Identity tokens and known credential arguments are redacted from command logs;
environment variable values are not logged.
