# `mcpm-tools mods deps`

List direct dependency declarations (version constraints, sides, and archive source paths) declared by each recognized mod in one or more files. This command reports declared metadata only and does not resolve installed candidates or conflicts.

[简体中文](../../docs-zh/mods/deps.md)

## Command form

```text
mcpm-tools mods deps [OPTIONS] [INPUT]...
```

## Arguments and options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Mod queries matched by filename, exact modid, then exact display name; redirected stdin appends one query per line. |
| `--file <FILE>` | Match by file path only; repeatable. |
| `--modid <MODID>` | Match by exact modid only; repeatable. |
| `--name <NAME>` | Match by exact display name only; repeatable. |
| `-a`, `--all` | Inspect every `.jar` and `.jar.disabled` file in the target directory; conflicts with queries. |
| `--input <TYPE>` | Interpret stdin lines as `unspecified` (default), `file`, `modid`, or `name`. |
| `-d`, `--directory <PATH>` | Base directory for relative filenames, modid/name lookup, and `--all`; defaults to `.`. |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict identification to specific loaders (`forge`, `neoforge`, `fabric`). |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file reads for `--all` and modid/name indexing (default: `10`). |
| `--no-cache` | Bypass the default read-only cache and parse archives directly. |
| `--cache-dir <PATH>` | Use an initialized cache directory; conflicts with `--no-cache`. |
| `--path-style <STYLE>` | Format source archive paths: `full` (default), `inner`, or `outer`. |
| `-H`, `--headers` | Print the column header row in Raw TSV mode; ignored by Console. |

## Examples

```sh
# Inspect declared dependencies of a single mod
mcpm-tools mods deps ./mods/create.jar

# Emit 9-column Raw TSV with headers for every mod in a directory
mcpm-tools mods deps -d ./mods -a --raw -H

# Bypass the cache and show only the innermost nested filename as source
mcpm-tools mods deps ./mods/example.jar --no-cache --path-style inner

# Query dependencies on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods deps -d /srv/mods --modid create -H --raw
```

## Output modes

### Console mode (default in a terminal)

Groups declarations by outer file, loader, and mod, showing name, modid, version, archive source, and each dependency entry. Mods with no dependencies print `Dependencies: none declared`. When a loader fails to parse a file, Console marks `Identification: incomplete` with the failed loader IDs.

### Raw mode (`--raw` or redirected stdout)

Emits one 9-column TSV row per dependency declaration (tabs, newlines, and backslashes are escaped). Mods declaring no dependencies emit no placeholder rows. Passing `-H` / `--headers` prints the following header row first:

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
```

| Column | Description |
| --- | --- |
| `path` | Outer archive path. |
| `source` | Declaring archive path formatted by `--path-style` (`full` joins nested layers with `!`; `inner` uses the innermost filename; `outer` uses the outer filename). |
| `loader` | Lowercase loader ID (`forge`, `neoforge`, `fabric`). |
| `modid` | Declaring mod's ID. |
| `version` | Declaring mod's version string. |
| `dep_kind` | Lowercase dependency kind: `required`, `optional`, `recommended`, `suggested`, `breaks`, or `conflicts`. |
| `dep_modid` | Target dependency mod ID. |
| `version_req` | Formatted version constraint (for example `*`, `>=1.20.1`, `(^1.0.0 && <2.0.0)`). |
| `side` | Lowercase side restriction: `client`, `server`, `both`, or empty when unspecified. |

## Caching and error handling

- Reuses cached loader metadata from `~/.mcpm/cache/mods` in read-only mode by default; pass `--no-cache` to parse archives directly.
- Passing no targets and omitting `-a` / `--all` prints usage guidance to stderr and exits non-zero.
- Individual file or loader failures write diagnostics to stderr while later files continue; any failure causes a non-zero exit status.

## Shared behavior

See [Mod commands](README.md#shared-behavior) for target selection, loader filters, archive path styles, read-only caching, and SSH execution.
