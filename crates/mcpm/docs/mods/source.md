# Remote mod sources

Search Modrinth and CurseForge projects, browse published files, download archives, and identify local mod files by their contents. To inherit a registered server's Minecraft version and loader defaults, see [Server mod sources](../server/mods-source.md).

[简体中文](../../docs-zh/mods/source.md)

## `mcpm-tools mods source search`

Search remote mod projects by keywords and compatibility filters.

```text
mcpm-tools mods source search [OPTIONS] [QUERY]
```

### Options

| Option | Description |
| --- | --- |
| `[QUERY]` | Search expression with keywords before optional `@version` and `@loader` fields; omit to browse using default filters. |
| `--source <SOURCE>` | Select a source (`modrinth`, `curseforge`, or `curseforge@KEY`). Repeat or separate with commas; explicit selections replace the default source list. |
| `--sources <SOURCES>` | Comma-separated source list; replaces the default source list and combines with `--source`. |
| `-g`, `--game-version <GAME_VERSION>` | Filter projects by Minecraft version. |
| `-l`, `--loader <LOADER>` | Filter projects by loader (for example `forge`, `neoforge`, `fabric`, `quilt`). |
| `--sort <SORT>` | Sort order: `default` (provider default), `downloads`, `updated`, or `newest` (Modrinth only). Defaults to `search_sort` from configuration (initially `downloads`). |
| `--offset <OFFSET>` | Number of projects to skip. Defaults to `0`. |
| `--limit <LIMIT>` | Results per page (`1..=100`; CurseForge accepts `1..=50`). Defaults to `page_limit` from configuration (initially `20`). |
| `-N`, `--no-ui` | Disable the TUI and print a Console list. |
| `-H`, `--headers` | Print one TSV header row in Raw mode; ignored by Console and TUI. |
| `-C <IONSPDU>` | Select columns by letter and disable the TUI: `I`=index, `O`=source, `N`=name, `S`=slug, `P`=id, `D`=summary, `U`=url. |
| `--columns <COLUMNS>` | Comma-separated column names (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`), combined with `-C`. Disables the TUI. |

### Examples

```sh
mcpm-tools mods source search create
mcpm-tools mods source search 'create @version 1.20.1 @loader fabric'
mcpm-tools mods source search 'create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)' --source curseforge
mcpm-tools mods source search "\"Steam 'n' Rails\" @loader forge" --sources modrinth,curseforge
mcpm-tools mods source search create -g 1.21.1 -l fabric -N -C IONP
mcpm-tools --raw mods source search create -H --limit 10
```

### Search expressions

`mcpm-tools mods source search` and `mcpm mods source search` share one search expression syntax. Place keywords before field filters and quote the complete expression for your shell.

| Syntax | Meaning |
| --- | --- |
| `create railways` | Send the whole keyword phrase to the provider without splitting into boolean AND terms. |
| `@version 1.20.1` | Match an exact Minecraft version. |
| `@loader fabric` | Match an exact loader name (case-insensitive); `forge` does not match `neoforge`. |
| `@version (1.20.1 \| 1.21.1)` | Match any version in the group (OR). |
| `@loader (forge \| neoforge)` | Match any loader in the group (OR). |
| `@version *` / `@loader *` | Clear that filter, including CLI options and server defaults. |

- Different fields combine with AND; alternatives within one group combine with OR and deduplicate automatically. Each field may appear at most once; use a group for multiple values.
- Precedence is: expression fields > `-g` / `-l` options > server defaults. Removing a field restores its default; use `*` to clear a default restriction.
- Quote keyword phrases containing `@`, `(`, `)`, `|`, or `&` with single or double quotes, or escape characters with a backslash. Write a literal backslash as `\\`.
- Regular expressions, negation, version ranges, and general nested boolean expressions are unsupported. Syntax errors report a one-based character column.
- Keyword matching and default sorting are controlled by each provider. CurseForge accepts at most 4 versions and 5 loaders per search, and unsupported loaders return explicit errors.

### Multi-source results and interactive browsing

All selected sources are queried concurrently. Each source keeps its own ordering and pagination; results are never merged or deduplicated across providers. When some sources fail, results from succeeding sources are still shown and errors write to stderr. If all sources fail, or any source fails in non-interactive mode, the command exits with a nonzero status.

- **TUI (default in terminals)**:
  - When multiple sources are selected, a source tab bar appears at the top. Switch tabs with `[` / `]`, number keys `1`–`9`, or mouse clicks without restarting the interface. Each source tab retains independent pagination, row selection, and detail scroll state.
  - Press `/` to edit the top search expression, `Enter` to re-run the search across all selected sources, or `Esc` to discard edits. Draft syntax errors are underlined in red; submitting an invalid expression moves the cursor to the offending column while preserving previous results.
  - At `@loader` or `@version`, a suggestion popup opens below the search field. Loader choices are `forge`, `neoforge`, and `fabric`. Minecraft version catalogs load in the background per source tab and stay cached for the session; if loading fails, manual input remains available and `Ctrl-R` retries. Navigate with `Up`/`Down` or `PageUp`/`PageDown`, and insert into the draft with `Enter`/`Tab` or a click; press `Enter` again to run the search. `Esc` closes the popup before discarding edits.
  - Press `Tab` / `Shift-Tab` to move focus among Search, Results, and Details; mouse clicks and scrolling are supported. Pressing `Enter` on a result opens its published files bound to the active source tab with all current version and loader filters; `Esc` returns to search.
  - In Details, move with `Up`/`Down` or `j`/`k`, press `c` to copy the full value, and press `Enter` to expand or collapse Details.
  - Result rows abbreviate Minecraft version series in descending order, showing up to three items followed by `(all N versions)`; Details wraps the complete sorted list. Compatibility metadata reflects provider responses; CurseForge may report only recent files.
- **Console (`-N` / `--no-ui`)**: With one selected source, the `source` column is omitted by default. With multiple sources, results print in source order under styled per-source headings with page counts.
- **Raw (`--raw` or redirected stdout)**: Includes `source` by default (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`) and prints rows in source order. Passing `-H` emits one header row when at least one source succeeds.

---

## `mcpm-tools mods source files`

List published files for remote mod projects (alias: `file`), with pagination, compatibility filtering, pinned file inspection, and dependency declarations.

```text
mcpm-tools mods source files [OPTIONS] [[SOURCE:]PROJECT]...
```

### Options

| Option | Description |
| --- | --- |
| `[[SOURCE:]PROJECT]...` | Target projects as platform Project IDs or exact slugs, optionally prefixed with `<source>:`. Redirected stdin appends one target per line. |
| `--source <SOURCE>` | Select a source; repeat or separate with commas. Replaces the default source list. |
| `--sources <SOURCES>` | Comma-separated source list; replaces the default source list. |
| `--selected <FILE_ID>` | Pin the specified file at the top of the list regardless of filters or current page (single project only). |
| `-g`, `--game-version <GAME_VERSION>` | Filter files by Minecraft version. |
| `-l`, `--loader <LOADER>` | Filter files by loader (alias `--loaders`); repeat or separate with commas to match any listed loader. |
| `--release-type <CHANNEL>` | Filter by release channel before pagination: `release`, `beta`, or `alpha`. |
| `--offset <OFFSET>` | Number of matching files to skip per project. Defaults to `0`. |
| `--limit <LIMIT>` | Maximum matching files per project (positive integer, newest first). Defaults to `page_limit` from configuration. |
| `-N`, `--no-ui` | Disable the TUI and print file summaries. |
| `-H`, `--headers` | Print one TSV header row before the first result in Raw mode; ignored by Console and TUI. |
| `-C <ISOPFNVRGLABDU>` | Select columns by letter and disable the TUI: `I`=index, `S`=selected, `O`=source, `P`=project, `F`=id, `N`=name, `V`=version, `R`=release, `G`=game-versions, `L`=loaders, `A`=filename, `B`=size, `D`=dependencies, `U`=url. |
| `--columns <COLUMNS>` | Comma-separated column names, combined with `-C`. Disables the TUI. |

### Examples

```sh
mcpm-tools mods source files sodium
mcpm-tools mods source files 688231
mcpm-tools mods source files modrinth:sodium curseforge:238222 -N
mcpm-tools mods source files sodium --selected yaoBL9D9
mcpm-tools mods source files 688231 -l fabric -g 1.21.1 --columns id,filename,dependencies
printf '%s\n' create create-steam-n-rails | mcpm-tools mods source files -H --raw
```

### Multi-source resolution and target prefixes

- Without a `<source>:` prefix, selected sources are tried in order until one resolves the project. With the default order `modrinth,curseforge`, passing a numeric CurseForge ID such as `688231` automatically falls back to CurseForge.
- With an explicit `<source>:` prefix (such as `modrinth:sodium` or `curseforge:238222`), lookup is locked to that source. The named source must belong to the active source selection; otherwise the command fails before running.
- If no selected source resolves the project, errors from each attempted source are combined and reported. Once a source resolves the project, subsequent file listing and pinned file lookups stay on that source without falling back.

### Pinned files, dependencies, and output format

- **Pinned file (`--selected`)**: Allowed only with a single project. A missing file or a file belonging to another project returns an error. In TUI, the pinned file appears under `Selected` and also retains its position in the main list (highlighted with the primary color). In Console and Raw, it appears once at the top. In Raw mode, the pinned row leaves `index` blank and sets `selected` to `true`.
- **Dependencies (`dependencies` / `-C D`)**: Formats declared dependencies as comma-separated `<kind>:<target>` entries, such as `required:P7dR8mSH,optional:gvQqBUqZ`. File-specific references appear as `<project>@file:<file_id>` or `file:<file_id>`. Console cards also print a `Dependencies` line when non-empty.
- **Unified column set**: Raw mode and explicit column selection share one 14-column order: `index`, `selected`, `source`, `project`, `id`, `name`, `version`, `release`, `game_versions`, `loaders`, `filename`, `size`, `dependencies`, `url` (`--columns` accepts both `game-versions` and `game_versions`, while Raw headers emit `game_versions`).
- **TUI browsing**: A single project without `-N` or explicit columns opens the TUI bound to the resolved source. Press `Tab` / `Shift-Tab` to switch between Files and Details, `Up`/`Down` or `j`/`k` to move, `PageUp`/`PageDown` to scroll by screen, `Left`/`Right` or `p`/`n` to fetch previous/next remote pages, `Home`/`End` to jump to boundaries, `Enter` to expand/collapse Details, `c` to copy the selected field, and `Esc` or `q` to leave. Multiple projects automatically use list output.

---

## `mcpm-tools mods source download`

Download one or more mod files from remote sources onto the local or remote execution host, verifying file size and checksums before publishing.

```text
mcpm-tools mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

| Option | Description |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | Download targets supporting optional source prefixes and inline version or file ID selectors. Redirected stdin appends one target per line. |
| `--source <SOURCE>` | Select a source; repeat or separate with commas. Replaces the default source list. |
| `--sources <SOURCES>` | Comma-separated source list; replaces the default source list. |
| `--mod-version <VERSION>` | Match an exact author-declared version (single target only; conflicts with `--file-id` and inline `@`). |
| `--file-id <FILE_ID>` | Download an exact platform file ID (single target only; conflicts with `--mod-version` and inline `@`). |
| `--release-type <CHANNEL>` | Filter by release channel when no explicit file ID is given: `release`, `beta`, or `alpha`. |
| `-g`, `--game-version <GAME_VERSION>` | Filter by Minecraft version when no explicit file ID is given. |
| `-l`, `--loader <LOADER>` | Filter by loader (alias `--loaders`) when no explicit file ID is given; repeat or separate with commas. |
| `-o`, `--output <FILE>` | Destination file path on the execution host (single target only; conflicts with `-O`). |
| `-O`, `--output-dir <DIR>` | Destination directory on the execution host (conflicts with `-o`); defaults to `.` when neither `-o` nor `-O` is set. |
| `-f`, `--force` | Replace existing destination files after verifying the downloaded bytes. |
| `-n`, `--dry-run` | Resolve targets, run disambiguation, and check local destination collisions without creating missing directories or transferring bytes. |
| `-H`, `--headers` | Print a TSV header row before the first completed record in Raw mode; ignored in Console. |

### Examples

```sh
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads
mcpm-tools mods source download sodium@mc1.21.1-0.6.0-fabric -g 1.21.1 -l fabric -o ./sodium.jar -n
mcpm-tools mods source download curseforge:238222@file:5846710 -O ./downloads
printf '%s\n' sodium lithium | mcpm-tools mods source download -g 1.21.1 -l fabric -O ./downloads -H --raw
```

### Version selection, verification, and output

- **Target selection**: Without an `@` selector, the newest compatible publication is downloaded. Use `@<version>` (or `--mod-version`) to match an exact author-declared version, or `@file:<file_id>` (or `--file-id`) to pin a specific publication.
- **Multi-source fallback**: Without `<source>:`, selected sources are tried in order and fallback continues if an earlier source does not have the project or has no matching file; an explicit `<source>:` locks that source and must belong to the active source selection.
- **Ambiguous version matches**: When an exact version matches multiple files, Console prompts interactively to select one; Raw prints the candidate list to stderr and marks that target as failed.
- **Dry run (`-n` / `--dry-run`)**: Runs full multi-source resolution, disambiguation, batch filename deduplication, and local destination collision checks (existing targets still fail without `-f`) without creating missing directories or transferring bytes, emitting planned file records.
- **Integrity checks**: Downloaded bytes are verified on the execution host against upstream file size and SHA-1/SHA-512 checksums before writing to the destination path. Existing files fail unless `-f` is specified.
- **Raw TSV columns**: Fixed as `input`, `source`, `project_id`, `project_name`, `version`, `file_id`, `filename`, `size`, `path`. Individual failures do not stop remaining targets; any failure exits with a nonzero status.

---

## `mcpm-tools mods source identify`

Identify local or remote mod files against configured remote sources using file content digests.

```text
mcpm-tools mods source identify [OPTIONS] [PATH]...
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]...` | Literal file paths on the execution host. Redirected stdin appends one path per line. |
| `--source <SOURCE>` | Select a source; repeat or separate with commas. Replaces the default source list. |
| `--sources <SOURCES>` | Comma-separated source list; replaces the default source list. |
| `-f`, `--force` | Bypass read-only identification cache hits and query all selected sources directly. |
| `-p`, `--parallelism <COUNT>` | Maximum simultaneous file lookups (positive integer; defaults to `[execution].parallelism` in the host's `backend/runtime.toml`, initially `10`). Output preserves input order. |
| `-C <IPOJFABRSQCG>` | Select columns by letter: default `IPOJFABRS` (`index`, `path`, `source`, `project`, `id`, `filename`, `size`, `role`, `status`); optional `Q`=query_status, `C`=cache_coverage, `G`=origin. |
| `--columns <COLUMNS>` | Comma-separated column names, combined with `-C` and `--column`. |
| `--column <COLUMN>` | Single column name; repeat to add more columns. |
| `-H`, `--headers` | Print one TSV header row in Raw mode; ignored in Console. |
| `--cache-dir <PATH>` | Initialized mod cache directory on the execution host (conflicts with `--no-cache`). |
| `--no-cache` | Disable cache lookup for this run (conflicts with `--cache-dir`). |

### Examples

```sh
mcpm-tools mods source identify ./mods/create.jar
mcpm-tools mods source identify --sources modrinth,curseforge -p 4 ./mods/a.jar ./mods/b.jar
mcpm-tools mods source identify --source 'curseforge@KEY' -f ./mods/create.jar
printf '%s\n' ./mods/a.jar ./mods/b.jar | mcpm-tools mods source identify
mcpm-tools --raw mods source identify -H ./mods/create.jar --columns path,source,project,id,status,query_status,cache_coverage,origin
```

### Concurrent identification and read-only cache

- **Multi-source concurrency**: Each file queries all selected sources concurrently while printing rows in input path order and source selection order. Repeated physical paths share one lookup and preserve every input position.
- **Match outcomes**: A unique verified match produces `matched`. No match, or multiple verified candidates without a unique match, produces `unmatched`. Per-file read or source failures do not stop remaining files and result in a nonzero exit status.
- **Read-only cache**: By default, the execution host's `~/.mcpm/cache/mods` (or `--cache-dir`) is checked first. Valid cached hits skip remote requests; cache misses query remote sources without writing back to the cache. Use `mcpm-tools mods cache --metas ident` to populate identification entries explicitly.
- **Force refresh (`-f` / `--force`)**: Skips cached identification hits and queries every selected source directly. Official CurseForge API keys and Curse.tools share `curseforge` cache entries, and credentials are never stored in cache.

---

## Shared behavior

### Source selection and configuration

All `mods source` commands share `--source` and `--sources`:

| Value | Meaning |
| --- | --- |
| `modrinth` | Modrinth API. |
| `curseforge` | CurseForge provider; uses the official API when `curseforge.api_key` is set in configuration, otherwise uses Curse.tools. |
| `curseforge@KEY` | Direct CurseForge official API using the supplied API key. |

- When neither `--source` nor `--sources` is passed, the default list is read from `~/.mcpm/frontend/sources.toml` (or `$MCPM_CONFIG_DIR/frontend/sources.toml`), defaulting to `["modrinth", "curseforge"]`.
- Duplicate canonical providers (such as specifying both `curseforge` and `curseforge@KEY`, or repeating `modrinth`) are rejected before any network request runs. Credential values are redacted from error messages and logs.
- `mods list` also accepts `--source` and `--sources` (plus `--mirrors` and `--mirror-timeout`) to customize embedded source lookups in TUI mode. In Console (`--no-ui`) and Raw modes, source and mirror options are ignored completely without validation or network access.

### Mirror routing and timeouts

All networked mod and cache commands (`mods source {search,files,download,identify}`, `mods install`, `mods list` TUI, `mods cache`, and `cache refresh ident`) also accept Host mirror options orthogonally to `--source` / `--sources`:

| Option | Description |
| --- | --- |
| `--mirrors <MIRROR1,MIRROR2,...>` | Ordered mirrors/sources tried on the execution Host for Mod API queries and file downloads (for example `bmclapi,mcim,official` or `official`). Replaces the Host's `backend/download.toml` order for this invocation. |
| `--mirror-timeout <CONNECT[:READ]>` | Positive integer seconds for connect and per-read timeouts. `CONNECT` alone sets `READ` to `3 * CONNECT`. |

- Credentials and API keys (such as `curseforge@KEY` or `frontend/sources.toml` `curseforge.api_key`) are never sent to third-party mirrors; they are only attached to direct official upstream requests.
- When a third-party mirror with a configured attribution notice handles a request, mcpm prints its notice once per process on stderr without interfering with stdout or TUI layouts.

Example `~/.mcpm/frontend/sources.toml`:

```toml
version = 1

[query]
default_sources = ["modrinth", "curseforge"]
search_sort = "downloads"
page_limit = 20

[curseforge]
api_key = ""
```

### Output modes

- **TUI**: Enabled by default in terminals for `search` and single-project `files`; pass `-N` / `--no-ui` or explicit column flags to leave TUI.
- **Console**: Styled, readable output using configured theme colors for sources and loaders; `NO_COLOR` disables colors while keeping layout.
- **Raw**: Activated by `--raw` or redirected stdout; outputs unstyled, escaped TSV and disables progress indicators. Progress, warnings, and errors always write to stderr.

### Remote execution (SSH)

All four `mods source` subcommands accept the global `--ssh <COMMAND>` and `--ssh-daemon <PATH>` options:

```sh
mcpm-tools --ssh 'ssh user@host' mods source search sodium -N
mcpm-tools --ssh 'ssh user@host' mods source download sodium -g 1.21.1 -l fabric -O /srv/downloads
mcpm-tools --ssh 'ssh user@host' mods source identify /srv/mods/create.jar
```

With `--ssh`, path resolution, file reads, digest computation, cache access, remote source requests, and download verification run on the remote host while interactive TUI and terminal rendering stay local.
