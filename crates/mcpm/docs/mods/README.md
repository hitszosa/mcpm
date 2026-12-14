# Mod commands (`mcpm-tools mods`)

`mcpm-tools mods` inspects, enables, disables, removes, verifies, caches, and backs up Minecraft mod archives independently of any server workspace, and queries or downloads from remote mod sources. To run mod commands with a registered server's loader, Minecraft version, and `mods/` directory, see [Server mod management](../server/mods/README.md). See [README](../README.md) for common options, exit codes, and output mode resolution priority.

[简体中文](../../docs-zh/mods/README.md)

## Entry point

```text
mcpm-tools mods [OPTIONS] <COMMAND>
```

Global options (`--format` / `--tui` / `--console` / `--tsv` / `--json`, `--ssh`, `--ssh-daemon`, `--log-level`, `--remote-logs`) apply to all `mods` subcommands except offline-only `dep-graph stats` and `dep-graph view -i`.

## Command map

### Inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `list` | Interactively browse or list mod declarations, versions, status, and loaders | [Mod list](list.md) |
| `info` | Inspect metadata, nested declarations, and dependencies for one or more mod files | [Mod info](info.md) |
| `deps` | List direct dependency declarations and version constraints for mods | [Dependency declarations](deps.md) |
| `digest` | Compute file size, SHA-1, and optional Murmur2 fingerprints | [File digests](digest.md) |

### Mod Management

| Command | Purpose | Documentation |
| --- | --- | --- |
| `enable` | Rename `.jar.disabled` to `.jar`, checking for newly introduced missing dependencies and conflicts first | [Enable, disable, and remove](lifecycle.md#mcpm-tools-mods-enable) |
| `disable` | Rename `.jar` to `.jar.disabled`, checking required dependencies of remaining enabled mods first | [Enable, disable, and remove](lifecycle.md#mcpm-tools-mods-disable) |
| `remove` (`rm`) | Safely delete regular outer mod files with dependency pre-checks and full-directory confirmation | [Enable, disable, and remove](lifecycle.md#mcpm-tools-mods-remove) |

### Verification & Graph

| Command | Purpose | Documentation |
| --- | --- | --- |
| `check` | Check a directory for missing dependencies, incompatible versions, conflicts, and duplicate top-level mods | [Dependency check](check.md) |
| `dep-graph` | Build dependency graph snapshots, view live or offline dependency trees, and inspect snapshot statistics | [Dependency graph](dep-graph.md) |

### Remote Sources

| Command | Purpose | Documentation |
| --- | --- | --- |
| `source` | Remote mod source configuration, search expression reference, and multi-source rules | [Remote sources overview](source/README.md) |
| `source search` | Search projects on Modrinth and CurseForge by keywords and compatibility filters | [Search projects](source/search.md) |
| `source files` | Browse project release files, versions, and dependency declarations | [Release files](source/files.md) |
| `source download` | Download and verify mod archives for specified projects or versions | [Download archives](source/download.md) |
| `source identify` | Identify local or remote mod archives by file content digest | [Identify by content](source/identify.md) |

### Caching & Backup

| Command | Purpose | Documentation |
| --- | --- | --- |
| `cache` | Explicitly import mod archives and cache loader metadata and remote source identification results | [Mod cache](cache.md) |
| `backup` | Create, apply, verify, compare, checksum, and delete read-only directory backups | [Mod backups](backup.md) |

### Syntax & Configuration Reference

| Document | Contents |
| --- | --- |
| [Filter expression syntax](filter.md) | Complete field, operator, and example reference for `mods list -F` and the TUI Filter card |
| [Remote sources and search expressions](source/README.md) | Complete `sources.toml` configuration reference and `source search` expression syntax |

## Common workflows

### Inspect a directory and troubleshoot dependencies

```sh
mcpm-tools mods list ./mods
mcpm-tools mods check ./mods -l fabric --external fabric:minecraft:1.21.1
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p
```

### Search and download mods from remote sources

```sh
mcpm-tools mods source search 'sodium @version 1.21.1 @loader fabric'
mcpm-tools mods source files sodium -g 1.21.1 -l fabric
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./mods
```

### Back up and verify before making changes

```sh
mcpm-tools mods backup create ./mods ./backups/before-update
mcpm-tools mods disable sodium -d ./mods
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update
```

## Shared conventions

### Remote execution (`--ssh`)

When `--ssh <COMMAND>` (and optional `--ssh-daemon <PATH>`) is provided, target directories, file paths, cache reads and writes, dependency analysis, and remote source requests execute on the target host while interaction and result presentation remain local.

```sh
mcpm-tools --ssh 'ssh -i key -p 2222 user@host' mods list /srv/mods --console
mcpm-tools --ssh 'ssh user@host' --json mods info -d /srv/mods -a
```

### Target selection rules

Per-item commands (`info`, `deps`, `enable`, `disable`, `remove`, `cache`) share the following target selection options:

| Option | Description |
| --- | --- |
| `[INPUT]...` | Positional queries matched in order by filename, exact mod ID, and exact display name |
| `--file <FILE>` | Match by file path only; repeatable |
| `--modid <MODID>` | Match by exact mod ID only; repeatable |
| `--name <NAME>` | Match by exact display name only; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the target directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each redirected stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-d`, `--directory <PATH>` | Target directory for relative filenames, `modid`/`name` lookup, and `-a`; defaults to `.` |

These per-item commands require at least one target via positional arguments, explicit flags, non-empty stdin, or `-a` / `--all`, exiting with code `1` if none is supplied. `list` defaults to scanning `.` when no input is provided.

### Loader selection

`list`, `info`, `deps`, `enable`, `disable`, `remove`, `cache`, `check`, and `dep-graph` (`build` and live `view`) support restricting which loaders participate in identification:

| Option | Description |
| --- | --- |
| `-l`, `--loader <LOADER>` | Select loaders (`forge`, `neoforge`, `fabric`); comma-separated or repeatable |
| `-L`, `--loaders <LOADERS>` | Comma-separated loader list merged with `--loader` |

When omitted, all three loaders are attempted and presented in Forge, NeoForge, Fabric order. When an archive is recognized by multiple loaders, each loader's declarations are retained separately.

### Archive path style (`--path-style`)

`list` and `deps` accept `--path-style <STYLE>` to control how nested archive paths are displayed. For `META-INF/jars/child.jar` nested inside `mods/example.jar`:

| Style | Display output |
| --- | --- |
| `full` (default) | `mods/example.jar!META-INF/jars/child.jar` |
| `inner` | `child.jar` |
| `outer` | `example.jar` |

### Read-only metadata cache

`list`, `info`, `deps`, `enable`, `disable`, `remove`, `check`, `dep-graph` (`build` and live `view`), and `source identify` query cached data in `~/.mcpm/cache/mods` in read-only mode by default, reusing valid hits and parsing source files on cache misses.

| Option | Description |
| --- | --- |
| `--no-cache` | Skip cache lookups and parse target archives directly |
| `--cache-dir <PATH>` | Use an initialized custom cache directory; mutually exclusive with `--no-cache` |

### Mirror routing and timeouts

Networked commands (`source`, `cache`, and `list` in TUI mode) accept mirror routing and timeout options:

| Option | Description |
| --- | --- |
| `--mirrors <MIRRORS>` | Ordered mirrors or download sources attempted on the execution host (for example `bmclapi,mcim,official` or `official`), overriding defaults |
| `--mirror-timeout <CONNECT[:READ]>` | Connect and per-response read timeouts in positive integer seconds; omitting `READ` sets it to `3 * CONNECT` |

### Output modes

All subcommands use the standard four output modes (`tui`, `console`, `tsv`, `json`). Tabular query and verification commands (`list`, `deps`, `digest`, `check`, `dep-graph stats`, `source search`, `source files`, `source identify`, `backup verify`, `backup checksum`, `backup verify-with`) default to `tsv` when stdout is redirected (subject to `non_tty_format`); write actions and hierarchical views default to `console` on both terminals and redirected output.
