# Server mod management (`mcpm mods`)

`mcpm mods` inspects, installs, enables, disables, removes, checks, graphs, caches, and identifies mods using a registered server's `mods/` directory, declared loader, Minecraft version, and runtime components. To operate on standalone directories independently of a server, see [Mod commands](../../mods/README.md). See [README](../../README.md) for common options, exit codes, and output mode resolution priority.

[简体中文](../../../docs-zh/server/mods/README.md)

## Entry points

All three entry points provide the same server `mods` subcommands; documentation in this directory uses `mcpm mods`:

| Entry point | Form |
| --- | --- |
| `mcpm` | `mcpm mods <command>` |
| `mcpm-server` | `mcpm-server mods <command>` |
| `mcpm-tools` | `mcpm-tools server mods <command>` |

Global options (`--format` / `--tui` / `--console` / `--tsv` / `--json`, `--ssh`, `--ssh-daemon`, `--log-level`, `--remote-logs`) apply to all server `mods` commands except offline-only `dep-graph view -i`.

## Command map

### Inspection

| Command | Purpose | Documentation |
| --- | --- | --- |
| `list` | Interactively browse or list mod declarations, versions, status, and loaders in the server's `mods/` directory | [Mod list](list.md) |
| `info` | Inspect full metadata, nested declarations, and dependencies for selected server mods | [Mod info](info.md) |
| `deps` | List direct dependency declarations and version constraints for selected server mods | [Dependency declarations](deps.md) |
| `digest` | Compute file size, SHA-1, and optional Murmur2 fingerprints for selected outer mod archives | [File digests](digest.md) |

### Mod Management

| Command | Purpose | Documentation |
| --- | --- | --- |
| `install` | Download and install compatible mods from remote sources directly into the server's `mods/` directory | [Install mods](install.md) |
| `enable` | Enable `.jar.disabled` files in the server's `mods/` directory after checking newly introduced dependencies and conflicts | [Enable, disable, and remove](lifecycle.md#mcpm-mods-enable) |
| `disable` | Disable `.jar` files in the server's `mods/` directory after checking required dependencies of remaining enabled mods | [Enable, disable, and remove](lifecycle.md#mcpm-mods-disable) |
| `remove` (`rm`) | Safely delete regular outer mod files in `mods/` with dependency pre-checks and full-directory confirmation | [Enable, disable, and remove](lifecycle.md#mcpm-mods-remove) |

### Verification & Graph

| Command | Purpose | Documentation |
| --- | --- | --- |
| `check` | Check for missing dependencies, incompatible versions, conflicts, and duplicate top-level mods using server runtime components | [Dependency check](check.md) |
| `dep-graph` | Build server dependency graph snapshots, or view forward and reverse dependency trees live or offline | [Dependency graph](dep-graph.md) |

### Remote Sources

| Command | Purpose | Documentation |
| --- | --- | --- |
| `source` | Server remote source compatibility defaults and configuration overview | [Server remote sources overview](source/README.md) |
| `source search` | Search remote projects using the server's Minecraft version and loader as defaults | [Search projects](source/search.md) |
| `source files` | Browse project release files using the server's version and loader as defaults | [Release files](source/files.md) |
| `source download` | Download mod files to a specified path or directory using server defaults | [Download archives](source/download.md) |
| `source identify` | Identify remote sources for selected mods in the server's `mods/` directory by content digest | [Identify by content](source/identify.md) |

### Caching

| Command | Purpose | Documentation |
| --- | --- | --- |
| `cache` | Explicitly cache mod archives, metadata, and remote identification results using the server's declared loader | [Mod cache](cache.md) |

### Syntax & Configuration Reference

| Document | Contents |
| --- | --- |
| [Filter expression syntax](../../mods/filter.md) | Complete syntax reference for `mcpm mods list -F` and the TUI Filter card |
| [Remote sources and search expressions](../../mods/source/README.md) | `sources.toml` configuration reference and `source search` expression syntax |

## Common workflows

### Search, install, and verify server mods

```sh
mcpm mods source search 'sodium' -s ./server
mcpm mods install sodium lithium -s ./server
mcpm mods check -s ./server
```

### Browse, toggle, and diagnose dependencies

```sh
mcpm mods list -s ./server
mcpm mods disable sodium -s ./server
mcpm mods dep-graph view -s ./server -p
```

### Manage mods on a remote server

```sh
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft --console
mcpm --ssh 'ssh user@host' mods install sodium -s /srv/minecraft --json
```

## Shared conventions

### Server target selection

All server `mods` commands accept `-s` / `--server <PATH>` to select a registered server directory or Remote workspace, defaulting to `.`. The target server must declare a supported mod loader (`fabric`, `forge`, `neoforge`); targeting a plugin server core (`paper`, `purpur`, `folia`, `leaves`) or a Vanilla server returns an error. See [Server commands](../README.md) for target resolution and workspace types.

### Mod file selection rules

Per-item commands (`info`, `deps`, `digest`, `enable`, `disable`, `remove`, `cache`, `source identify`) share the following target selection options:

| Option | Description |
| --- | --- |
| `[INPUT]...` | Positional queries matched in order by filename, exact mod ID, and exact display name |
| `--file <FILE>` | Match by path relative to `mods/` (also accepts a `mods/` prefix); repeatable |
| `--modid <MODID>` | Match by exact mod ID only; repeatable |
| `--name <NAME>` | Match by exact display name only; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each redirected stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |

File paths must stay within the server's `mods/` directory; absolute paths and parent traversal (`..`) are rejected. These per-item commands require at least one target via positional arguments, explicit flags, non-empty stdin, or `-a` / `--all`; `list` lists all mods by default when input is omitted.

### Loader, runtime components, and cache

- **Automatic loader and runtime components**: `list`, `info`, `deps`, `enable`, `disable`, `remove`, `check`, `dep-graph`, and `cache` automatically use the server's declared loader, and `check`, `dep-graph`, and lifecycle commands automatically inject the server's Minecraft and loader runtime components.
- **Read-only metadata cache**: Inspection and check commands query the configured mod cache in read-only mode by default; pass `--no-cache` to bypass cache lookups and parse archives directly.
- **Remote execution**: When targeting a Remote workspace or passing `--ssh`, server metadata reads, file scanning, cache access, dependency analysis, and remote source requests execute on the remote host while interaction and rendering remain local.
