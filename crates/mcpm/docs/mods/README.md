# Mod commands (`mcpm-tools mods`)

Inspect, cache, and back up Minecraft mod archives, and query remote mod sources. To run equivalent commands against a registered server's declared loader and `mods/` directory, see [Server mod management](../server/mods.md).

[简体中文](../../docs-zh/mods/README.md)

## Command form

```text
mcpm-tools mods [OPTIONS] <COMMAND>
```

## Command map

Commands follow the categorized sections shown by `mcpm-tools mods --help`:

### Inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `list` | Browse or list mod declarations, versions, enabled status, and loaders. | [Mod list](list.md) |
| `info` | Inspect metadata, nested declarations, and dependencies for selected mod files. | [Mod info](info.md) |
| `deps` | List direct dependency declarations and version constraints. | [Mod dependencies](deps.md) |
| `digest` | Compute file size, SHA-1, and optional Murmur2 fingerprints. | [Server mods: digest](../server/mods.md#mcpm-mods-digest) |

### Mod Management

| Command | Purpose | Documentation |
| --- | --- | --- |
| `enable` | Enable `.jar.disabled` files as `.jar` with dependency and conflict checks. | [Mod lifecycle](lifecycle.md#mcpm-tools-mods-enable) |
| `disable` | Disable `.jar` files as `.jar.disabled` with dependent checks. | [Mod lifecycle](lifecycle.md#mcpm-tools-mods-disable) |
| `remove` (`rm`) | Safely remove outer mod files with dependency and confirmation checks. | [Mod lifecycle](lifecycle.md#mcpm-tools-mods-remove) |

### Verification & Graph

| Command | Purpose | Documentation |
| --- | --- | --- |
| `check` | Check mod dependencies, conflicts, and duplicate top-level mods in a directory. | [Mod dependency check](check.md) |
| `dep-graph` | Build directory dependency graphs, view dependency trees, or summarize saved snapshots. | [Mod dependency graph](dep-graph.md) |

### Remote Sources

| Command | Purpose | Documentation |
| --- | --- | --- |
| `source` | Search Modrinth and CurseForge projects, browse published files, download archives, and identify mods by content. | [Remote mod sources](source.md) |

### Caching & Backup

| Command | Purpose | Documentation |
| --- | --- | --- |
| `cache` | Explicitly import mod archives and cache loader metadata and source matches. | [Mod cache](cache.md) |
| `backup` | Create, verify, compare, checksum, apply, and delete read-only directory backups. | [Mod backups](backup.md) |

## Shared behavior

### Remote execution (`--ssh`)

Global options `--ssh <COMMAND>` and `--ssh-daemon <PATH>` are accepted before or after any subcommand. When `--ssh` is provided, directory lookups, file reads, cache operations, and remote source requests execute on the target host, while interaction and presentation stay local.

```sh
mcpm-tools --ssh 'ssh -i key -p 2222 user@host' mods list /srv/mods -N
mcpm-tools --ssh 'ssh user@host' --raw mods info -d /srv/mods -a
```

### Target selection and empty input contract

Item-scoped commands (`info`, `deps`, `enable`, `disable`, `remove`, `cache`) share one selection model:

| Option | Description |
| --- | --- |
| `[INPUT]...` | Positional queries matched by filename, then exact modid, then exact display name. |
| `--file <FILE>` | Match by file path only; repeatable. |
| `--modid <MODID>` | Match by exact modid only; repeatable. |
| `--name <NAME>` | Match by exact display name only; repeatable. |
| `-a`, `--all` | Select every `.jar` and `.jar.disabled` file in the target directory; conflicts with explicit queries. |
| `--input <TYPE>` | Interpret redirected stdin lines as `unspecified` (default, automatic matching), `file`, `modid`, or `name`. |
| `-d`, `--directory <PATH>` | Base directory for relative filenames, modid/name lookup, and `--all`; defaults to `.`. |

When no positional arguments, explicit selectors, non-empty stdin lines, or `-a` / `--all` are supplied, item-scoped commands print usage guidance to stderr and exit with a non-zero status. `list` is the exception: omitting inputs lists every mod in the current directory (`.`).

### Loader selection

`list`, `info`, `deps`, `enable`, `disable`, `remove`, `cache`, `check`, and `dep-graph` (`build` / live `view`) accept loader filters:

| Option | Description |
| --- | --- |
| `-l`, `--loader <LOADER>` | Select a loader (comma-separated or repeatable). |
| `-L`, `--loaders <LOADERS>` | Select comma-separated loaders; combined with `--loader`. |

Supported values are `forge`, `neoforge`, and `fabric`. Omitting both options attempts all three loaders in Forge, NeoForge, Fabric order. Archives recognized by multiple loaders keep each loader's declarations separately.

### Archive path styles (`--path-style`)

`list` and `deps` accept `--path-style <STYLE>` to format nested archive chains. For `META-INF/jars/child.jar` nested inside `mods/example.jar`:

| Style | Output |
| --- | --- |
| `full` (default) | `mods/example.jar!META-INF/jars/child.jar` |
| `inner` | `child.jar` |
| `outer` | `example.jar` |

### Read-only metadata cache

`list`, `info`, `deps`, `enable`, `disable`, `remove`, `check`, and `dep-graph` (`build` / live `view`) query cached loader metadata in `~/.mcpm/cache/mods` in read-only mode by default, reusing hits and parsing archives directly on misses. Read-only queries never import files or modify cached entries.

| Option | Description |
| --- | --- |
| `--no-cache` | Bypass the cache and parse archives directly. |
| `--cache-dir <PATH>` | Use an initialized cache directory instead of the default; conflicts with `--no-cache`. |
