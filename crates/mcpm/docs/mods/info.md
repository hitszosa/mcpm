# `mcpm-tools mods info`

Inspect metadata, enabled status, nested archive declarations, and dependencies for one or more mod files. Renders readable hierarchical details in Console mode and compact NDJSON in Raw mode.

[简体中文](../../docs-zh/mods/info.md)

## Command form

```text
mcpm-tools mods info [OPTIONS] [INPUT]...
```

## Arguments and options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Mod queries matched by filename, exact modid, then exact display name; redirected stdin appends one query per line. |
| `--file <FILE>` | Match by file path only without falling back to modid or name; repeatable. |
| `--modid <MODID>` | Match by exact modid only; repeatable. |
| `--name <NAME>` | Match by exact display name only; repeatable. |
| `-a`, `--all` | Inspect every `.jar` and `.jar.disabled` file in the target directory; conflicts with queries. |
| `--input <TYPE>` | Interpret stdin lines as `unspecified` (default), `file`, `modid`, or `name`. |
| `-d`, `--directory <PATH>` | Base directory for relative filenames, modid/name lookup, and `--all`; defaults to `.`. |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict identification to specific loaders (`forge`, `neoforge`, `fabric`). |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file reads for `--all` and modid/name indexing (default: `10`); independent file inputs remain sequential. |
| `--no-cache` | Bypass the read-only cache and parse archives directly. |
| `--cache-dir <PATH>` | Use an initialized cache directory; conflicts with `--no-cache`. |

## Examples

```sh
# Inspect a single mod archive
mcpm-tools mods info ./mods/sodium.jar

# Look up a mod by ID in a directory for Fabric only
mcpm-tools mods info -d ./mods --modid fabric-api -l fabric

# Emit Raw NDJSON for all mods and extract modids and versions with jq
mcpm-tools mods info -d ./mods -a --raw | jq -r '.metadata[].records[].info | "\(.modid)\t\(.version)"'

# Inspect mods on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods info -d /srv/mods --modid create
```

## Output modes

### Console mode (default in a terminal)

Displays each file's path, enabled status (`enabled` / `disabled`), and per-loader declarations including nested archives and dependencies. Files are separated by blank lines, followed by loader-filtered counts and a read-only cache hit summary.

### Raw mode (`--raw` or redirected stdout)

Emits **NDJSON** (one compact JSON object per selected file) with no blank separator lines and no trailing summary. Each JSON object contains:

| Field | Type | Description |
| --- | --- | --- |
| `path` | string | Outer archive path. |
| `filename` | string | Outer archive filename. |
| `enabled` | boolean | Whether the archive is enabled (`true` for `.jar`, `false` for `.jar.disabled`). |
| `metadata` | array | Recognized loader entries, each containing `loader`, `loader_name`, and `records` (each with `info` and nested `source` chain). |
| `failed_loaders` | array | Loader IDs that failed to parse this file; files with failed loaders are still emitted even when `metadata` is empty. |

## Selection and error handling

- Passing no targets and omitting `-a` / `--all` prints usage guidance to stderr and exits non-zero.
- Without loader filters, an archive unrecognized by all loaders is reported as an error; with `-l` / `-L`, files unrecognized by the chosen loaders without errors are skipped.
- Individual file or loader failures write diagnostics to stderr while later files continue; any failure causes a non-zero exit status.

## Shared behavior

See [Mod commands](README.md#shared-behavior) for target selection, loader filters, read-only caching, and SSH execution.
