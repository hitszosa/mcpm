# Server mod management (`mcpm mods`)

Inspect, check, graph, digest, cache, and install mods using a registered server's `mods/` directory, declared mod loader, Minecraft version, and runtime components. Local servers, explicit `--ssh`, and registered Remote workspaces share identical command forms and behavior. Target selection is defined in [Server overview](README.md).

[简体中文](../../docs-zh/server/mods.md)

> All three server entry points (`mcpm mods`, `mcpm-server mods`, and `mcpm-tools server mods`) expose the exact same subcommands; examples below use `mcpm mods`.

## Command map

Commands follow the categorized sections shown by `mcpm mods --help`:

| Group | Commands | Purpose |
| --- | --- | --- |
| **Inspection** | `list`, `info`, `deps`, `digest` | Browse mods, inspect metadata and dependencies, and compute archive digests. |
| **Mod Management** | `install`, `enable`, `disable`, `remove` (`rm`) | Install remote mods (see [Server mod sources](mods-source.md#mcpm-mods-install)), and enable, disable, or safely remove mods with dependency checks. |
| **Verification & Graph** | `check`, `dep-graph` | Verify dependency health and duplicate mod declarations; build and inspect dependency graphs. |
| **Remote Sources** | `source` | Search, browse, download, and identify remote mods using server version and loader defaults (see [Server mod sources](mods-source.md)). |
| **Caching & Backup** | `cache` | Explicitly cache server mod archives and metadata using the server's declared loader. |

> Running `mods` commands against a plugin server core (`paper`, `purpur`, `folia`, `leaves`) returns an explicit error.

## `mcpm mods list`

Browse or list mod declarations, versions, enabled status, and loaders in a registered server's `mods/` directory.

```text
mcpm mods list [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` | Optional file selection; omitting all inputs lists every mod. File paths are relative to the server's `mods/` directory (`mods/` prefixes accepted). |
| `-N`, `--no-ui` | Disable the TUI and print a formatted Console list. |
| `-F`, `--filter <FILTER>` | Filter displayed rows using [Filter syntax](../mods/filter.md) (`@name`, `@modid`, `@version`, `@file`, `@status`, `@loaders`). |
| `-E`, `--expanded` | Expand all branches or print every declaration including nested mods. |
| `-C <INMVFSL>` / `--columns` / `--column` | Select columns (default: `index`, `name`, `modid`, `version`, `filename`, `loaders`; add `status` on demand). |
| `-H`, `--headers` | Print the header row in Raw TSV mode. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent outer-archive reads (default: `10`). |
| `--no-cache` | Bypass the default read-only cache and parse files directly. |

### Examples

```sh
mcpm mods list -s ./server
mcpm mods list -s ./server -N -C INMVFSL -F "@status =disabled"
mcpm mods list -s ./server --raw -H -E --index-type tree
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft -N -p 4
```

### Behavior

- Identifies mods exclusively with the server's declared loader (no loader override options).
- Raw mode emits pure TSV without tree indentation or `[Fabric]` / `(+N mods)` decorations; see [`mcpm-tools mods list`](../mods/list.md) for full column and mode specifications.

---

## `mcpm mods info`

Inspect metadata, enabled status, nested declarations, and dependencies for selected server mods.

```text
mcpm mods info [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; omitting all targets and `-a` exits non-zero. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent reads for `--all` and modid/name indexing (default: `10`). |
| `--no-cache` | Bypass the default read-only cache and parse archives directly. |

### Examples

```sh
mcpm mods info -s ./server --modid create
mcpm mods info -s ./server -a --raw | jq -r '.path'
```

### Behavior

- Console mode prints hierarchical details and a trailing read-only cache summary; Raw mode emits compact **NDJSON** (`path`, `filename`, `enabled`, `metadata`, `failed_loaders`), detailed in [`mcpm-tools mods info`](../mods/info.md).

---

## `mcpm mods deps`

List direct dependency declarations and version constraints for selected server mods.

```text
mcpm mods deps [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent reads for `--all` and modid/name indexing (default: `10`). |
| `--no-cache` | Bypass the default read-only cache and parse archives directly. |
| `--path-style <STYLE>` | Format source archive paths: `full` (default), `inner`, or `outer`. |
| `-H`, `--headers` | Print the 9-column header row in Raw TSV mode. |

### Examples

```sh
mcpm mods deps -s ./server --modid create
mcpm mods deps -s ./server -a --raw -H
```

### Behavior

- Reuses cached loader metadata in read-only mode by default (disable with `--no-cache`).
- Raw mode emits 9-column flat TSV (`path`, `source`, `loader`, `modid`, `version`, `dep_kind`, `dep_modid`, `version_req`, `side`); see [`mcpm-tools mods deps`](../mods/deps.md) for field definitions.

---

## `mcpm mods digest`

Compute file size, SHA-1, and optional CurseForge-compatible Murmur2 fingerprints for selected outer mod archives in a server. The standalone `mcpm-tools mods digest <FILE>...` accepts literal file paths and shares the same output format.

```text
mcpm mods digest [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `--murmur2` | Also compute the CurseForge-compatible Murmur2 fingerprint. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files for indexing and hashing (default: `10`). |
| `-H`, `--headers` | Print the `file	size	sha1	murmur2` header row in Raw TSV mode. |

### Examples

```sh
mcpm mods digest -s ./server create --murmur2
mcpm mods digest -s ./server -a --raw -H -p 4
printf '%s\n' create jei | mcpm mods digest -s ./server --input modid
```

### Behavior

- File selections and `-a` / `--all` skip mod metadata parsing so corrupt or unrecognized archives still hash cleanly; `--modid` and `--name` selections index using the server's declared loader.
- Each unique physical outer archive is printed once in selection order; individual failures continue and cause a non-zero exit status.
- Raw mode emits fixed 4-column TSV: `file`, `size`, `sha1`, `murmur2` (unrequested or failed fields are empty).

---

## `mcpm mods enable`

Enable disabled `.jar.disabled` files in the server's `mods/` directory (renaming them to `.jar`) after checking against the server's declared loader and runtime components for missing requirements, incompatible versions, declared conflicts, or duplicate top-level mod IDs.

```text
mcpm mods enable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `-f`, `--force` | Proceed despite detected dependency impacts and overwrite an existing regular file at the destination path. |
| `-n`, `--dry-run` | Preview planned state changes and dependency impacts without modifying files. |
| `-H`, `--headers` | Print the `source_path	target_path	status	dry_run` header row in Raw TSV mode. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file identifications during impact analysis. |
| `--no-cache` | Bypass the default read-only cache and parse archives directly. |

### Examples

```sh
mcpm mods enable -s ./server sodium
mcpm mods enable -s ./server --file sodium-fabric.jar.disabled -n
mcpm mods enable -s ./server -a -f
```

### Behavior

- Automatically uses the server's declared loader and runtime components (Minecraft and loader versions) for incremental impact analysis, reporting only newly introduced problems while ignoring pre-existing unrelated issues.
- Idempotency, destination collision safety, nested sub-mod protection, interactive confirmation, and Raw 4-column TSV output match [`mcpm-tools mods enable`](../mods/lifecycle.md#mcpm-tools-mods-enable).

---

## `mcpm mods disable`

Disable enabled `.jar` files in the server's `mods/` directory (renaming them to `.jar.disabled`) after checking whether remaining enabled mods lose any required dependencies.

```text
mcpm mods disable [OPTIONS] [INPUT]...
```

### Options

Accepts the same options as `mcpm mods enable`.

### Examples

```sh
mcpm mods disable -s ./server sodium
mcpm mods disable -s ./server --modid iris -n
printf '%s\n' sodium iris | mcpm mods disable -s ./server --input modid -f
```

### Behavior

- Reports only newly broken required dependencies on remaining enabled mods; see [`mcpm-tools mods disable`](../mods/lifecycle.md#mcpm-tools-mods-disable) for confirmation prompts, safety boundaries, and Raw 4-column TSV output.

---

## `mcpm mods remove`

Safely delete regular outer `.jar` and `.jar.disabled` files from the server's `mods/` directory (alias: `rm`). Cache entries are never affected.

```text
mcpm mods remove [OPTIONS] [INPUT]...
mcpm mods rm [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `-y`, `--yes` | Confirm removing every mod file when `-a` / `--all` is used (required in Raw or non-interactive mode). |
| `-f`, `--force` | Proceed despite detected dependency impacts (also satisfies `-a` / `--all` confirmation). |
| `-n`, `--dry-run` | Preview planned removals and dependency impacts without deleting files. |
| `-H`, `--headers` | Print the `path	filename	size	status` header row in Raw TSV mode. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file identifications during impact analysis. |
| `--no-cache` | Bypass the default read-only cache and parse archives directly. |

### Examples

```sh
mcpm mods remove -s ./server sodium
mcpm mods rm -s ./server --file fabric-api.jar -n
mcpm mods remove -s ./server -a -y
```

### Behavior

- Removing enabled `.jar` files checks remaining enabled mods against the server's runtime components; removing only `.jar.disabled` files or emptying the directory with `-a` skips dependency blocking.
- See [`mcpm-tools mods remove`](../mods/lifecycle.md#mcpm-tools-mods-remove) for confirmation handshakes, outer-archive protection, symlink rejection, and Raw 4-column TSV output.

---

## `mcpm mods check`

Check mod dependency health for a registered server, reporting missing requirements, incompatible versions, declared conflicts, duplicate top-level mods, and identification failures via exit status.

```text
mcpm mods check [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.`. |
| `--no-cache` | Bypass the mod cache for this check and identify files directly. |
| `-p`, `--parallelism <COUNT>` | Maximum number of mod files identified concurrently (positive integer). |
| `--external <LOADER:MODID[:VERSION]>` | Add extra external components; repeatable. Combines with runtime components injected from the server registration. |
| `--include-disabled` | Include `.jar.disabled` files in the check. By default, only enabled `.jar` files are scanned. |
| `--allow-incomplete` | Treat identification failures as warnings instead of failing the exit status. |
| `-H`, `--headers` | Print the TSV header row in Raw mode; ignored in Console. |

### Examples

```sh
mcpm mods check -s ./server
mcpm mods check -s ./server --include-disabled --no-cache -p 4
mcpm --raw mods check -s ./server -H
mcpm --ssh 'ssh user@host' mods check -s /srv/minecraft
```

### Behavior and exit status

- Selects the server's registered loader and injects its runtime environment components (such as Minecraft and loader versions) automatically.
- Problem categories, exit code rules (`0` only when healthy and complete, otherwise `1` with a stderr summary), and Console / Raw 7-column TSV output match [`mcpm-tools mods check`](../mods/check.md).

---

## `mcpm mods dep-graph`

Build dependency graphs or view dependency trees for a registered server. Server scope provides `build` and `view` only (for saved-snapshot statistics, use standalone [`mcpm-tools mods dep-graph stats`](../mods/dep-graph.md#mcpm-tools-mods-dep-graph-stats)).

### `mcpm mods dep-graph build`

Build a dependency graph on the server host and export JSON locally.

```text
mcpm mods dep-graph build [OPTIONS]
```

#### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.`. |
| `-o`, `--output <FILE>` | Write graph JSON to a local file, overwriting any existing file. Omit to write to stdout. |
| `--no-cache` | Bypass the mod cache for this build and identify files directly. |
| `-p`, `--parallelism <COUNT>` | Maximum number of mod files identified concurrently (positive integer). |
| `--external <LOADER:MODID[:VERSION]>` | Add extra external components; repeatable. |
| `--include-disabled` | Include `.jar.disabled` files when building the graph. |

#### Examples

```sh
mcpm mods dep-graph build -s ./server -o graph.json
mcpm mods dep-graph build -s ./server --no-cache | mcpm-tools mods dep-graph stats
mcpm --ssh 'ssh user@host' mods dep-graph build -s /srv/minecraft -o remote-graph.json
```

When `-o` is omitted and stdout is an interactive terminal (neither redirected nor passed `--raw`), the command stops before building the graph to avoid flooding the terminal.

### `mcpm mods dep-graph view`

Inspect a registered server's dependency tree live, or view a locally saved graph JSON.

```text
mcpm mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

#### Options

| Option | Description |
| --- | --- |
| `-i`, `--from-file <FILE>` | Inspect a locally saved graph JSON (alias: `--input`); pass `-` to read from stdin. Conflicts with `--ssh`, `-s`, `--no-cache`, `--include-disabled`, `--external`, and `--parallelism`. |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace for live mode; defaults to `.`. |
| `--no-cache` | Bypass the mod cache in live mode. |
| `--include-disabled` | Include `.jar.disabled` files in live mode. |
| `--external <LOADER:MODID[:VERSION]>` | Add extra external components in live mode; repeatable. |
| `--parallelism <COUNT>` | Maximum concurrent file identifications in live mode. Long option only (`-p` is reserved for `--problem`). |

View and filter options (`[LOADER:MODID]...`, `-R`/`--reverse`, `-S`/`--ignore-isolated-root`, `-g`/`-G`/`-X`, `-t`/`-T`, `-r`/`--rule`, `-p`/`--problem`, `--duplicate-primary`/`--no-duplicate-primary`) match [`mcpm-tools mods dep-graph view`](../mods/dep-graph.md#view-and-filter-options).

#### Examples

```sh
# View server problems live
mcpm mods dep-graph view -s ./server -p

# View reverse dependents live
mcpm mods dep-graph view -s ./server fabric:fabric-api -R

# Inspect a saved snapshot or pipe from build
mcpm mods dep-graph view -i graph.json --problem
mcpm mods dep-graph build -s ./server | mcpm mods dep-graph view -p
```

#### Live and offline mode selection

- Passing `-i` / `--from-file` (or `--input`) runs locally in offline mode.
- When `-i` is omitted, no live options (`-s`, live build flags, or `--ssh`) are specified, and stdin is non-terminal with non-empty data, the command reads graph JSON from stdin in offline mode.
- Otherwise, the command runs in live mode, building and filtering the graph in a single request on the server host.

---

## `mcpm mods cache`

Explicitly import server mod archives into the cache and generate or refresh loader metadata (`meta`) and remote source matches (`ident`) for the server's declared loader.

```text
mcpm mods cache [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory; defaults to `.`. |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `--mode <MODE>` | Import strategy for new objects: `copy` (default), `hard-link`, or `prefer-hard-link`. |
| `--metas <METAS>` / `--meta <META>` / `--no-metas` | Select metadata categories to compute (default: `meta,ident`). |
| `--sources <SOURCES>` / `--source <SOURCE>` | Select remote sources queried during `ident` (default: `modrinth,curseforge`). |
| `-f`, `--force` | Force reidentification of requested results. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files during scanning, import, and identification (default: `10`). |
| `--details` | Print per-file records in Console mode. |

### Examples

```sh
mcpm mods cache -s ./server -a -p 4
mcpm mods cache -s ./server --modid create --metas meta
mcpm --ssh 'ssh user@host' mods cache -s /srv/minecraft -a -f
```

### Behavior

- Computes metadata only for the server's declared loader while always storing whole outer archives; see [`mcpm-tools mods cache`](../mods/cache.md) for caching semantics and output schema.
- With `--ssh` or a registered Remote workspace, file reads, cache writes, remote provider requests, and API keys execute on the target host.

---

## Remote sources and installation

- **Remote sources and installation (`source`, `install`)**: See [Server mod sources](mods-source.md).

## Shared behavior

- **Server path resolution**: File inputs are relative to the server's `mods/` directory; `mods/` prefixes are accepted, while absolute paths and parent traversal (`..`) are rejected.
- **Empty selection contract**: `info`, `deps`, `digest`, `enable`, `disable`, `remove`, and `cache` exit non-zero with usage guidance on stderr when no targets, non-empty stdin, or `-a` / `--all` are supplied. `list` defaults to listing all mods when given no inputs.
- **Remote execution**: Explicit `--ssh` or a registered Remote workspace runs server metadata loading, file scanning, cache operations, dependency analysis, and remote source requests on the target host while keeping interaction and display local.
- **Common options**: See [common options](../README.md#common-options) for global output, color, and logging flags.
