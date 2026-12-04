# Server mod check and dependency graph

Run dependency health checks, export dependency graphs, and view dependency trees for registered modded servers. Commands inherit the registered server's `mods/` directory, loader, Minecraft version, and runtime components automatically across local servers, explicit `--ssh`, and saved Remote workspaces. Target selection is defined in [Server overview](README.md).

> Note: Other server mod commands (`list`, `info`, `deps`, `digest`, `cache`) remain documented in the [legacy server mods guide](../legacy/server/mods.md) for now. Remote source commands are in [Server mod sources](mods-source.md).

[简体中文](../../docs-zh/server/mods.md)

## `mcpm mods check`

Check mod dependency health for a registered server, reporting missing requirements, incompatible versions, declared conflicts, duplicate top-level mods, and identification failures via exit status.

```text
mcpm mods check [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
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
- Plugin server cores (`paper`, `purpur`, `folia`, `leaves`) have no mod loader and return an explicit error.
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
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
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
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace for live mode. Defaults to `.`. |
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

See [common options](../README.md#common-options) for global output, color, and logging flags.
