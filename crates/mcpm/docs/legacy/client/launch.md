> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# `mcpmc launch`

Prepare and launch one or more installed client versions. There is no `--all`.

```sh
mcpmc launch [VERSION ...] [--directory PATH] [OPTIONS]
mcpmc launch 1.18.1 --directory "$HOME/Downloads/.minecraft" --java /path/to/java
mcpmc launch "Pack A" "Pack B" --directory "$HOME/Downloads/.minecraft" --username Player
mcpmc launch --directory "$HOME/Downloads/.minecraft"
mcpmc launch 1.21.1 --max-memory 4096 --width 1280 --height 720
mcpmc launch 1.21.1 --jvm-arg=-XX:+UseG1GC --game-arg=--fullscreen
mcpmc launch 1.21.1 --game-output null
mcpmc launch 1.21.1 --json
```

IDs are the version directory names shown by `mcpmc list`. Duplicate IDs are removed, preserving argument order. Every selected version gets a preparation and launch attempt before waiting for any child to exit. A failed version does not prevent the others from launching. The command stays running until every started child has been waited for; an unsuccessful child exit also fails the command.

Without IDs, an interactive `Console` session (terminal `stdin`/`stdout`/`stderr` and non-`dumb` `TERM`) opens a terminal selector: `Up`/`Down` selects one version, `Enter` launches it, and `Esc`/`Ctrl-C` cancels before preparation or process creation (exiting `0` with 0 bytes on `stdout`). Non-interactive sessions, `TERM=dumb`, and `--json` disable the selector and require explicit `VERSION` IDs (launch never accepts `--all`).

`--directory` / `-d` selects the Minecraft root. The default is the last directory named exactly `.minecraft` in pwd, or pwd itself. In `Console` mode, an inferred-root hint on `stderr` suggests `mcpmc launch --directory .`; `JSON` mode suppresses that hint.

Each version uses its own version directory as the default game and working directory. Libraries/assets remain shared under the Minecraft root. `--game-directory` overrides this; `--shared-game-directory` instead uses the root. These two flags conflict. Relative directory overrides resolve against the root.

## Java and identity

| Option | Behavior |
| --- | --- |
| `--java PATH` | Configured Java executable; defaults to `java` on PATH. No automatic runtime discovery/download. |
| `--java-version-check minimum\|exact\|skip` | Default minimum; checks manifest majorVersion during preparation. |
| `--java-arch ARCH`, `--java-bits 32\|64` | Override host platform defaults for the selected JVM. Known architectures imply bitness unless explicitly overridden. |
| `--username NAME` | Defaults to offline `Player`. |
| `--uuid UUID` | Override offline UUID or supply the online account UUID. |
| `--access-token TOKEN` | Switch to supplied online identity; requires UUID. Also reads `MCPM_ACCESS_TOKEN`. |
| `--user-type TYPE` | Override default `legacy` offline / `msa` online. |
| `--xuid ID`, `--client-id ID` | Optional supplied account fields; require token. |

Tokens are not printed in launch status or help environment values. Login and refresh are not performed. Use an existing token from the environment with:

```sh
mcpmc launch 1.21.1 --username Player --uuid ACCOUNT_UUID
# MCPM_ACCESS_TOKEN must already be set for online identity.
```

## Game and runtime configuration

| Options | Behavior |
| --- | --- |
| `--min-memory MIB`, `--max-memory MIB`, `--stack-size KIB` | Positive JVM sizes; no implicit memory override. Minimum cannot exceed maximum. |
| `--jvm-arg VALUE`, `--game-arg VALUE` | Repeatable argument appends. Quote spaces; use `--jvm-arg=-X...` for flag values. |
| `--main-class CLASS` | Override the resolved main class. |
| `--working-directory PATH` | Override only process cwd; defaults to game directory. |
| `--width N`, `--height N` | Positive window dimensions, required together. |
| `--fullscreen`, `--demo` | Enable corresponding game options. |
| `--server ADDRESS`, `--port PORT` | Legacy server connection; port requires server. |
| `--quick-play-singleplayer WORLD`, `--quick-play-multiplayer ADDRESS`, `--quick-play-realms ID` | Mutually exclusive; conflict with legacy server; require support in profile arguments. |
| `--libraries-directory PATH`, `--assets-directory PATH`, `--client-jar PATH` | Override installed resource locations. |
| `--natives-directory PATH` | Native directory; defaults to `versions/<version>/<version>-natives` and remains after exit. |
| `--use-existing-natives` | Requires native directory; disables extraction. |
| `--no-logging-config` | Omit manifest logging configuration. |
| `--verify none\|default\|strict\|shallow` | Optional pre-launch integrity checks. Default none; strict hashes all four resource categories, shallow checks sizes. |

The underlying check currently targets standard cache/JAR locations. Combining `--verify` other than `none` with a custom libraries/assets/JAR location is rejected. Required local files are checked for existence even without full verification. There is no downloading, loader installation, or automatic dependency repair.

## Process output and lifecycle

| Options | Behavior |
| --- | --- |
| `--game-output inherit\|null` | Defaults to `inherit` in `Console` mode and `null` in `JSON` mode; `null` suppresses child stdout and stderr. Combining `--json` with `--game-output inherit` is rejected with exit status `2`. Child stdin is always `null`. |
| `--clear-env` | Clear inherited child environment before overrides. |
| `--env KEY=VALUE` | Repeatable child environment assignments. |
| `--unset-env KEY` | Repeatable removals; take precedence over assignments. |

Preparation uses the configured environment for the Java version probe as well. If the environment is cleared, supply a usable PATH or an absolute Java path. In `Console` mode, inherited game output shares the command's streams; pass `--game-output null` if you want only lifecycle status lines. In `JSON` mode, `--game-output` defaults to `null` automatically to keep `stdout` valid NDJSON, and `--json --game-output inherit` fails immediately before scanning directories or prompting (`stdout` 0 bytes, single-line `{"error": ...}` on `stderr`, exit status `2`). Extracted natives remain in `<version>-natives` after exit and are overwritten by subsequent launches.

## Output modes

See [README](../../README.md) for global `Output options`, the priority chain, and error formatting.

- **Supported modes**: `console`, `json` only (**no `tsv`** and no `tui`).
- **Defaults**: `console` on both interactive terminals (TTY) and redirected output (non-TTY; not overridden by `cli.toml` `[output] non_tty_format`).
- Explicitly requesting `--tsv` or `--tui` (or via `MCPM_FORMAT`) exits immediately with status `2`.
- **Console**:
  - **`Interactive` (TTY)**: streams colored lifecycle status lines (`Preparing <version>`, `Started <version>  PID <pid>`, `Exited <version>  <status>`) flushed immediately; per-version launch/wait failures are written to `stderr`. `NO_COLOR` disables styling.
  - **`Plain` (non-TTY default)**: streams ANSI-free single-line status lines flushed immediately (`Preparing <version>`, `Started <version> pid=<N>`, `Exited <version> exit_code=<N>` or `Exited <version> signal=<S>`).
- **JSON** (`--json`): real-time **NDJSON** event stream — one compact JSON object per line on `stdout`, flushed immediately as each lifecycle event occurs. Every event has 7 fixed top-level keys (`null` when absent):

| Field | Type | Description |
| --- | --- | --- |
| `event` | `string` | `"preparing"`, `"started"`, `"exited"`, or `"failed"`. |
| `version` | `string` | Version directory name. |
| `pid` | `number \| null` | Child process ID (set on `started`, `exited`, and wait-stage `failed`; `null` otherwise). |
| `exit_code` | `number \| null` | Numeric child exit code on `exited` (when not terminated by a signal). |
| `signal` | `number \| null` | POSIX termination signal number on `exited` (when killed by a signal). |
| `success` | `boolean \| null` | `null` on `preparing`/`started`; child success boolean on `exited`; `false` on `failed`. |
| `error` | `object \| null` | Structured `ErrorJson` object (`remote`, `message`, `causes`, `branches`, `tips`) on `failed`; `null` otherwise. |

```json
{"event":"preparing","version":"1.21.1","pid":null,"exit_code":null,"signal":null,"success":null,"error":null}
{"event":"started","version":"1.21.1","pid":48210,"exit_code":null,"signal":null,"success":null,"error":null}
{"event":"exited","version":"1.21.1","pid":48210,"exit_code":0,"signal":null,"success":true,"error":null}
```

### Exit codes and `stderr`

- `0`: all started child processes exited with code `0`, or interactive selection was cancelled (`0` bytes on `stdout`).
- **`N` (single version)** / **`128 + S` (single version killed by POSIX signal `S`)**: when a single version is launched and `wait()` completes with a non-zero exit code or signal, that exit code (or `128 + S`) is passed through directly without extra `error:` wrapping (`JSON` `stderr` stays 0 bytes).
- `1`: single version failed to prepare/spawn/wait, or multiple versions had any failure or non-zero exit (`JSON` emits `failed` / `exited` events on `stdout` with 0 bytes on `stderr`; `Console` writes error chains to `stderr`), or precondition/fatal/output I/O errors. Even if writing to `stdout` fails (e.g. `BrokenPipe`), all already-started child processes are waited and reaped before exiting so game processes are never orphaned.
- `2`: invalid CLI arguments, conflicting flags, `--tsv`, `--tui`, or `--json --game-output inherit`.

## Diagnostic launch logs

Use the global `--log-level info` for planning, resource verification, Java version checks, native extraction stages, process creation, PID and exit status. `debug` adds routine completion messages, each native archive extraction, platform/path/library decisions and the final redacted executable/argument list. `trace` adds individual native entry paths, skipped exclusions, sizes and required-file inspections. Default is `warn`. Logs are written to `stderr`; game output retains `--game-output` behavior. Tokens and common credential arguments are redacted; environment values are omitted.

```sh
mcpmc launch 1.18.1 --no-logging-config --log-level debug
```
