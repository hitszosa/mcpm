> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# `mcpmc check`

Check declared client JARs, libraries, native archives, assets, and logging configuration files without changing files.

```sh
mcpmc check [VERSION ...] [--directory PATH] [--all]
mcpmc check 1.18.1 "My Modpack" --directory "$HOME/Downloads/.minecraft"
mcpmc check --directory "$HOME/Downloads/.minecraft"
mcpmc check --all --directory "$HOME/Downloads/.minecraft"
mcpmc check --all --libraries hash --assets skip --asset-index skip --version-jar skip --logging skip --json
mcpmc check 1.21.1 --json
```

## Selection and verification scope

Version IDs are directory names shown by `mcpmc list`. Multiple IDs are processed in argument order, with duplicates removed. `--all` checks all discovered versions, including broken ones, and conflicts with explicit IDs.

Without IDs or `--all`, an interactive `Console` session (terminal `stdin`/`stdout`/`stderr` and non-`dumb` `TERM`) opens a terminal selector on `stderr`. Use `Up`/`Down` to select one version, `Enter` to check, or `Esc`/`Ctrl-C` to cancel (exiting `0` with 0 bytes on `stdout`). Non-interactive sessions, `TERM=dumb`, and `--json` disable the selector and require explicit `VERSION` IDs or `--all` (otherwise failing with exit status `1`).

`--directory` (`-d`) selects the Minecraft root. When omitted, the last directory named exactly `.minecraft` in the current path is used, falling back to the current directory. In `Console` mode, an inferred-root hint on `stderr` suggests `--directory .`; `JSON` mode suppresses that hint.

Each category accepts `size`, `hash`, or `skip`: `--libraries` defaults to `hash`, `--assets` to `size`, `--asset-index` to `hash`, `--version-jar` to `hash`, and `--logging` to `hash`. Hash mode checks the declared size first, then SHA-1; a size mismatch stops that file's check before hashing. Size mode reads file metadata only. Missing required size/hash metadata produces an unverified result. A skipped index is still read when asset object checks need it. Client JAR checks resolve inherited versions and explicit `jar` aliases. Logging checks use the effective launch manifest (including inheritance and HMCL patches) and inspect the declared `logging.client` file in `assets/log_configs/`. An absent declaration is skipped; XML contents are not validated.

Applicable libraries and natives are selected from the current OS, architecture, and OS version; optional launch features are unset. This check does not establish mod/Java completeness or launchability.

Use `--strict` to set all five categories to `hash`, or `--shallow` to set all five to `size`. These presets conflict with each other and with every individual policy flag (`--libraries`, `--assets`, `--asset-index`, `--version-jar`, `--logging`), regardless of argument order.

## Progress display

In `Console` mode when `stderr` is a non-`dumb` terminal, a four-line progress display appears on `stderr` and clears on completion:

```text
Step 3/6 Checking libraries (version)
[Main Progress Bar]
23/5000 [libraries/example.jar]
[Step Progress Bar]
```

For multiple versions, an additional top bar shows completed/total versions and the current version. Reports print above the progress area. Default checks have six steps: preparation, client JAR, libraries, logging configuration, asset index, and asset objects (disabled categories are omitted). `JSON` mode, redirected `stderr`, and `TERM=dumb` disable progress indicators.

## Output modes

See [README](../../README.md) for global `Output options`, the priority chain, and error formatting.

- **Supported modes**: `console`, `json` only (**no `tsv`** and no `tui`).
- **Defaults**: `console` on both interactive terminals (TTY) and redirected output (non-TTY; not overridden by `cli.toml` `[output] non_tty_format`).
- Explicitly requesting `--tsv` or `--tui` (or via `MCPM_FORMAT`) exits immediately with status `2`.
- **Console**:
  - **`Interactive` (TTY)**: colored per-version report (`<version> [intact|unverified|failed]`, `options:`, `summary:`, and `[failed]` / `[unverified]` entries with full paths and `caused by:` chains), separated by blank lines. `NO_COLOR` disables colors.
  - **`Plain` (non-TTY default)**: ANSI-free, unwrapped key-value blocks (`version:`, `state:`, `options:`, `summary:`, and non-empty `issues:` / `unverified:` lists with issue kind, full paths, messages, and `caused by:` chains) so pipes and agents capture every diagnostic from `stdout` alone.
- **JSON** (`--json`): top-level JSON **Array** (`[]` for empty `--all`), preserving argument order (deduplicated) or `--all` directory order. Explicit missing or broken versions appear as `state: "failed"` array elements. Fixed fields per element:

| Field | Type | Description |
| --- | --- | --- |
| `version` | `string` | Version directory name. |
| `state` | `string` | `"intact"`, `"unverified"`, or `"failed"`. |
| `intact` | `boolean` | `true` when the version passed with zero issues and zero unverified files. |
| `options` | `object` | All 5 policies: `libraries`, `assets`, `asset_index`, `version_jar`, `logging` (`"size" \| "hash" \| "skip"`). |
| `summary` | `object` | Counts: `files`, `verified`, `unverified`, `failed`, `issues` (`number`). |
| `issues` | `array` | Structured failures: `target` (`{kind, name, classifier}`), `path` (`string \| null`), `kind` (one of 12 stable variants: `path`, `version`, `root_mismatch`, `io`, `missing_file`, `not_a_file`, `size_mismatch`, `hash_mismatch`, `invalid_checksum`, `library`, `assets`, `missing_metadata`), `message` (`string`), `causes` (`string[]`). |
| `unverified` | `array` | Unverified files: `target` (`{kind, name, classifier}`), `path` (`string`), `mode` (`"size" \| "hash" \| "skip"`), `reason` (`"no size metadata" \| "no SHA-1 metadata" \| "skipped"`). |

`target.kind` is one of `"version"`, `"version_jar"`, `"logging"`, `"library"`, `"asset_index"`, or `"asset_object"`.

```json
[{"version":"1.21.1","state":"intact","intact":true,"options":{"libraries":"hash","assets":"size","asset_index":"hash","version_jar":"hash","logging":"hash"},"summary":{"files":120,"verified":120,"unverified":0,"failed":0,"issues":0},"issues":[],"unverified":[]}]
```

### Exit codes and `stderr`

- `0`: all selected versions are `intact`, `--all` found no versions (`[]` in JSON), or interactive selection was cancelled (`0` bytes on `stdout`). `JSON` `stderr` is 0 bytes.
- `1` (verification findings): any version is `failed` or `unverified` (including explicit version load failures). The complete report is written to `stdout` and **`stderr` stays 0 bytes** for business errors in both `Console` and `JSON` modes.
- `1` (fatal/precondition errors): invalid root directory, directory scan failure, or missing version in non-interactive mode (`stdout` 0 bytes; `stderr` receives `error:` or a single-line `{"error": ...}` JSON object in `--json`).
- `2`: invalid CLI syntax, conflicting flags (`--strict` with individual flags, etc.), `--tsv`, or `--tui`.
