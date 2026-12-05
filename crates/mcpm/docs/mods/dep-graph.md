# Mod dependency graph

Build dependency graphs from a mod directory, inspect dependency trees live or from saved JSON snapshots, and summarize saved graph files. For registered servers, see [Server mod management](../server/mods.md#mcpm-mods-dep-graph).

[简体中文](../../docs-zh/mods/dep-graph.md)

## `mcpm-tools mods dep-graph build`

Scan mod files in a directory, build a dependency graph, and export JSON. Useful for saving snapshots for offline queries or piping into `view` and `stats`.

```text
mcpm-tools mods dep-graph build [OPTIONS] [DIR]
```

### Arguments

| Argument | Description |
| --- | --- |
| `[DIR]` | Directory containing mod files. Defaults to `.`. Only the top level is scanned. |

### Options

| Option | Description |
| --- | --- |
| `-o`, `--output <FILE>` | Write graph JSON to a local file, overwriting any existing file. Omit to write to stdout. |
| `-l`, `--loader <LOADER>` | Select loaders (`forge`, `neoforge`, `fabric`). Repeat or separate with commas. |
| `-L`, `--loaders <LOADERS>` | Comma-separated loader list; combines with `--loader`. |
| `--no-cache` | Bypass the default read-only mod cache and identify files directly. Conflicts with `--cache-dir`. |
| `--cache-dir <PATH>` | Use an initialized cache directory instead of `~/.mcpm/cache/mods` on the target host. |
| `-p`, `--parallelism <COUNT>` | Maximum number of mod files identified concurrently (positive integer). |
| `--external <LOADER:MODID[:VERSION]>` | Add an external component; repeat to add more. Omitting the version matches by identity alone. |
| `--include-disabled` | Include `.jar.disabled` files when building the graph. By default, only enabled `.jar` files are scanned. |
| `--ssh <COMMAND>` / `--ssh-daemon <PATH>` | Scan and build the graph on the remote host, then export JSON locally. |

### Examples

```sh
mcpm-tools mods dep-graph build ./mods -o graph.json
mcpm-tools mods dep-graph build ./mods -l fabric --external fabric:minecraft:1.21.1 -o graph.json
mcpm-tools mods dep-graph build ./mods --include-disabled -p 4 | mcpm-tools mods dep-graph view --problem
mcpm-tools --raw mods dep-graph build ./mods
```

### Interactive terminal guard

When `-o` / `--output` is omitted and stdout is an interactive terminal (neither redirected nor forced with `--raw`), the command stops before scanning mods and returns an error advising `-o <FILE>`, redirection, or `--raw` so large JSON snapshots do not flood the terminal.

### Export behavior

- Scans enabled `.jar` files by default and recursively identifies nested JARs declared by each loader.
- Individual identification failures are recorded in `identification_failures` and reported on stderr without aborting the export.
- The exported JSON captures declared relations, candidate versions, and identification failures without modifying mod files.

---

## `mcpm-tools mods dep-graph view`

Render a colored dependency tree in forward or reverse direction. Runs live against the target directory by default, or reads a saved graph JSON via `-i` or piped stdin.

```text
mcpm-tools mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### Arguments

| Argument | Description |
| --- | --- |
| `[LOADER:MODID]...` | Root nodes to display (for example `fabric:sodium`). Omit to display all nodes with candidates, sorted by loader and mod ID. |

### Input and live-build options

| Option | Description |
| --- | --- |
| `-i`, `--from-file <FILE>` | Inspect a locally saved graph JSON (alias: `--input`); pass `-` to read from stdin. Conflicts with `--ssh` and all live-build options below. |
| `-d`, `--directory <DIR>` | Mod directory to scan in live mode. Defaults to `.`. |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders in live mode. |
| `--no-cache` / `--cache-dir <PATH>` | Read-only cache controls in live mode. |
| `--include-disabled` | Include `.jar.disabled` files in live mode. |
| `--external <LOADER:MODID[:VERSION]>` | Add external components in live mode; repeatable. |
| `--parallelism <COUNT>` | Maximum concurrent file identifications in live mode. Long option only (`-p` is reserved for `--problem`). |

### View and filter options

| Option | Description |
| --- | --- |
| `-R`, `--reverse` | Reverse view: follow incoming relations to show which mods depend on or reference each target. |
| `-S`, `--ignore-isolated-root` | Hide roots with no displayed children (alias: `--iir`), except selected duplicate top-level mod problems. |
| `-g`, `--ignore <MOD>` | Ignore a neighboring mod (`loader:id`, `:id`, or `id`); repeatable. |
| `-G`, `--ignores <MODS>` | Comma-separated ignore list; combines with `--ignore`. |
| `-X`, `--no-default-ignores` | Disable the default ignore for `minecraft`; explicit ignores still apply. |
| `-t`, `--type <TYPE>` | Show a relation type (`required`, `optional`, `recommended`, `suggested`, `breaks`/`break`, `conflicts`/`conflict`); repeatable. Replaces the default set. |
| `-T`, `--types <TYPES>` | Comma-separated relation types; combines with `--type`. |
| `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | Filter a relation type by match state (`matched`, `unmatched`, `unknown`, or `all`). The last rule for a type wins and overrides `--problem`. |
| `-p`, `--problem` | Show dependency/conflict problems and duplicate top-level mods; disables the default `minecraft` ignore and hides unrelated isolated roots. |
| `--duplicate-primary` | Select duplicate top-level mods and paths leading to them; combines with `--rule`. Conflicts with `--no-duplicate-primary`. |
| `--no-duplicate-primary` | Disable duplicate top-level mod selection (overriding `--problem`); labels on visible nodes remain shown. |

### Examples

```sh
# View problems live in a mod directory
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p

# View reverse dependents live
mcpm-tools mods dep-graph view -d ./mods fabric:fabric-api -R

# Inspect a saved snapshot offline
mcpm-tools mods dep-graph view -i graph.json --types required,optional,breaks,conflicts

# Pipe build into view
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph view --problem
```

### Live and offline mode selection

- Passing `-i` / `--from-file` (or `--input`) selects local offline mode; `-` reads from stdin. It cannot be combined with `--ssh`, `-d`, `-l`, `-L`, `--no-cache`, `--cache-dir`, `--include-disabled`, `--external`, or `--parallelism`.
- When `-i` is omitted, no live options or `--ssh` are specified, and stdin is non-terminal with non-empty data, the command reads graph JSON from stdin in offline mode to preserve `build | view` pipelines.
- Otherwise, the command runs in live mode, building the graph on the target host and returning only the filtered tree.

### Tree presentation rules

- **Default scope**: Shows `required`, `breaks`, and `conflicts` relations while ignoring `minecraft`. Explicitly requested root nodes always remain visible.
- **Forward folding**: Each node expands at its shallowest depth; deeper occurrences collapse with `[shared]`. References to an active ancestor stop and display `[cycle]`.
- **Reverse view (`-R`)**: Expands each visible incoming path without collapsing shared nodes, stopping only at `[cycle]`. Edge annotations marked `parent:` show the constraint declared against the parent node.
- **Candidate markers**: `[no candidate]` indicates an unresolved target. Multi-candidate nodes list each top-level, nested, or external candidate separately. Multiple top-level mods sharing `(loader, modid)` display `[duplicate primary: N]`.
- **Incomplete identification**: When any archive failed identification, a warning header appears above the tree.

---

## `mcpm-tools mods dep-graph stats`

Validate a locally saved dependency graph JSON snapshot and print node, candidate, edge, and failure counts.

```text
mcpm-tools mods dep-graph stats [OPTIONS] [FILE]
```

### Arguments

| Argument | Description |
| --- | --- |
| `[FILE]` | Saved graph JSON file; omit or pass `-` to read from stdin. |

### Options

| Option | Description |
| --- | --- |
| `-H`, `--headers` | Print the TSV header row in Raw mode; ignored in Console. |

### Examples

```sh
mcpm-tools mods dep-graph stats graph.json
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph stats --raw -H
```

### Output modes

- **Console**: Multi-line summary showing `Nodes`, `Candidates` (broken down by `primary`, `nested`, and `external`), `Edges`, `Empty nodes`, and `Identification failures`.
- **Raw (`--raw` or redirected stdout)**: Single-row 7-column TSV:

```text
nodes	primary	nested	external	edges	empty_nodes	identification_failures
```

Runs locally without reading any mod directory, and rejects `--ssh`. Returns an error if `FILE` is omitted and stdin is a terminal or empty.

See [common options](../README.md#common-options) for global output, color, and logging flags.
