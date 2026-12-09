# Remote mod sources (`mcpm-tools mods source`)

`mcpm-tools mods source` searches projects on remote platforms such as Modrinth and CurseForge, browses release files, downloads verified archives, and identifies local or remote mods by content digest. To apply a registered server's Minecraft version and loader automatically, see [Server remote mod sources](../../server/mods/source/README.md).

[简体中文](../../../docs-zh/mods/source/README.md)

## Command map

```text
mcpm-tools mods source <COMMAND> [OPTIONS]
```

| Command | Purpose | Documentation |
| --- | --- | --- |
| `search` | Search remote platforms by keywords and compatibility expressions | [Search projects](search.md) |
| `files` (`file`) | Browse release files for one or more projects by project ID or exact slug | [Release files](files.md) |
| `download` | Download and verify mod archives for specified projects, versions, or file IDs | [Download archives](download.md) |
| `identify` | Identify remote projects and release files for local or remote mods by content digest | [Identify by content](identify.md) |

All four subcommands support `--ssh <COMMAND>` (and optional `--ssh-daemon <PATH>`) to run path resolution, cache lookups, platform requests, and verified downloads on the remote host while keeping interactive TUI and rendering local.

## `sources.toml` configuration reference

When `--source` / `--sources`, `--sort`, or `--limit` are not provided on the command line, mcpm reads `sources.toml` from the configuration directory (default `~/.mcpm`, overridable via `$MCPM_CONFIG_DIR`, alongside `cli.toml`). Built-in defaults apply when the file does not exist.

### Complete template

```toml
version = 1

[query]
default_sources = ["modrinth", "curseforge"]
search_sort = "downloads"
page_limit = 20

[curseforge]
api_key = ""
```

### Field reference

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `version` | integer | `1` | Configuration schema version; currently fixed at `1` |
| `query.default_sources` | string array | `["modrinth", "curseforge"]` | Default source list when `--source` / `--sources` is omitted (must be non-empty, with non-empty entries) |
| `query.search_sort` | string | `"downloads"` | Default sort order for `source search`: `"default"`, `"downloads"`, `"updated"`, or `"newest"` |
| `query.page_limit` | integer | `20` | Default results per page for `source search` and `source files` (`1`–`100`; CurseForge caps page size at `50`) |
| `curseforge.api_key` | string | `""` | Optional personal CurseForge official API key; when non-empty, `curseforge` uses the official API; when empty, it uses Curse.tools |

## Multi-source selection and mirror routing

### Source selection (`--source` / `--sources`)

All `mods source` commands, `mods cache`, and `mods list` in TUI mode share these source values (explicit values replace `default_sources` from `sources.toml`):

| Value | Description |
| --- | --- |
| `modrinth` | Modrinth API |
| `curseforge` | CurseForge source: uses the official API when `curseforge.api_key` is configured, otherwise uses Curse.tools |
| `curseforge@KEY` | Access the official CurseForge API directly using the given API key |

- Duplicate canonical sources are rejected, and credential values are omitted from error messages and logs.
- In `files` and `download`, targets may carry a `<source>:` prefix (such as `modrinth:sodium` or `curseforge:238222`) to pin a source; that source must be present in the active source list. Without a prefix, active sources are tried in order and the first source that resolves the project is used for subsequent queries.

### Mirror routing and timeouts

Networked `mods source` commands accept mirror options independently of `--source`:

| Option | Description |
| --- | --- |
| `--mirrors <MIRROR1,MIRROR2,...>` | Ordered mirrors or download sources attempted on the execution host (for example `bmclapi,mcim,official` or `official`), overriding defaults |
| `--mirror-timeout <CONNECT[:READ]>` | Connect and per-response read timeouts in positive integer seconds; omitting `READ` sets it to `3 * CONNECT` |

Personal credentials and API keys are attached only on direct requests to official upstream endpoints.

## Search expression syntax

`mcpm-tools mods source search` and `mcpm mods source search` share the same search expression syntax (quote the entire expression as a single argument in your shell).

### Basic structure

```text
[keywords...] [@version <value-or-OR-group>] [@loader <value-or-OR-group>]
```

Keywords precede field clauses; omitting the entire expression browses popular projects matching the active filters.

### Available fields

| Field | Description | Examples |
| --- | --- | --- |
| `@version` | Exact Minecraft version match | `@version 1.21.1`, `@version (1.20.1 \| 1.21.1)` |
| `@loader` | Exact loader name match (case-insensitive; `forge` and `neoforge` are distinct) | `@loader fabric`, `@loader (forge \| neoforge)` |

### Operators and special values

| Syntax | Description |
| --- | --- |
| `create railways` | Multiple keyword terms joined with spaces and submitted verbatim to the platform |
| `(A \| B)` | Logical OR group within a single field, automatically deduplicated |
| `@version *` / `@loader *` | Clear the filter for that field (including CLI `-g` / `-l` and server defaults) |
| `'...'` / `"..."` | Quote literal keyword phrases containing `@`, `(`, `)`, `\|`, `&`, or spaces |
| `\x` | Escape a single syntax character; write literal backslash as `\\` |

### Combination and precedence rules

- **Implicit AND**: Different fields are combined with AND automatically without writing `&`. Each field may appear at most once; place multiple values inside `(A | B)`.
- **Filter precedence**: Expression fields > CLI `-g` / `-l` options > server defaults. Fields omitted from the expression inherit CLI or server defaults; use `*` to clear a default filter.
- **Value format and platform limits**: Version and loader values allow ASCII letters, digits, `.`, `-`, `_`, and `+`, without regexes, ranges, negation, or nested parentheses. CurseForge supports up to 4 game versions and 5 loaders per search.
- **Error reporting**: Syntax errors report a 1-based column number.

### Search expression examples

```text
# Search by keyword with a single version and loader
create @version 1.20.1 @loader fabric

# Match multiple candidate versions and loaders
create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)

# Keyword phrase containing quotes and special characters
"Steam 'n' Rails" @loader forge

# Clear default version restriction and filter by loader only
sodium @version * @loader fabric
```
