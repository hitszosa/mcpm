# Dependency graph (`mcpm-tools mods dep-graph`)

Build dependency graph snapshots from a mod directory, inspect forward or reverse dependency trees live or offline, and inspect node and edge counts of saved snapshots. For registered servers, see [`mcpm mods dep-graph`](../server/mods/dep-graph.md).

[简体中文](../../docs-zh/mods/dep-graph.md)

---

## `mcpm-tools mods dep-graph build`

Scan mod files in a directory, build the dependency graph, and export it as a versioned JSON snapshot (`format_version: 2`) for offline analysis or piping into `view` and `stats`.

```text
mcpm-tools mods dep-graph build [OPTIONS] [DIR]
```

### Options

| Option | Description |
| --- | --- |
| `[DIR]` | Directory containing mod files; defaults to `.`; scans only the top level |
| `-o`, `--output <FILE>` | Write the graph JSON to a local file (overwriting if present); when omitted, writes to `stdout` when redirected or with `--json` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification (`forge`, `neoforge`, `fabric`) |
| `--external <LOADER:MODID[:VERSION]>` | Add an external runtime component; repeatable; omitting version matches by identifier |
| `--include-disabled` | Include `.jar.disabled` files when building the graph; by default only enabled `.jar` files are scanned |
| `-p`, `--parallelism <COUNT>` | Maximum mod files identified concurrently (positive integer) |
| `--no-cache` | Skip read-only cache lookups and parse files directly; mutually exclusive with `--cache-dir` |
| `--cache-dir <PATH>` | Use an initialized custom cache directory instead of `~/.mcpm/cache/mods` |

See [README](../README.md) for global options.

### Examples

```sh
# Build a dependency graph and save it to a local file
mcpm-tools mods dep-graph build ./mods -o graph.json

# Restrict loader and declare an external runtime component
mcpm-tools mods dep-graph build ./mods -l fabric --external fabric:minecraft:1.21.1 -o graph.json

# Pipe directly into dep-graph view to inspect problems
mcpm-tools mods dep-graph build ./mods --include-disabled -p 4 | mcpm-tools mods dep-graph view --problem

# Print snapshot JSON to a terminal, or combine with -o for a JSON write receipt
mcpm-tools mods dep-graph build ./mods --json
mcpm-tools mods dep-graph build ./mods -o graph.json --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Prints a write confirmation line with `-o`; writes the graph JSON snapshot to `stdout` when redirected without `-o` |
| `json` | `--json` / `--format json` | Writes the graph snapshot to `stdout` without `-o`, or writes the file and emits a JSON receipt object with `-o` |

### Output format

#### Console

With `-o <FILE>`, prints a confirmation line:

```text
Wrote dependency graph to graph.json (4.00KiB (4096 bytes))
```

When redirected or piped without `-o`, writes the full dependency graph JSON snapshot directly to `stdout` and sends diagnostics to `stderr`. On an interactive terminal without `-o` and without `--json`, the command prompts you to pass `-o`, redirect stdout, or specify `--json`, and exits with code `1`.

#### JSON

Receipt schema when combined with `-o <FILE>`:

```ts
type DepGraphBuildReceipt = {
  output: string;
  bytes: number;
  identification_failures: number;
};
```

Example (with `-o graph.json`):

```json
{
  "output": "graph.json",
  "bytes": 4096,
  "identification_failures": 0
}
```

When `-o` is omitted, `stdout` emits the complete versioned dependency graph snapshot JSON (`format_version: 2`), identical to the file written by `-o`.

### Notes

- **Recursive nested identification**: Building the graph recursively identifies nested JARs declared by loaders. Per-file identification failures are counted in `identification_failures` while successfully identified entries are exported normally.
- **Remote execution**: With `--ssh`, directory scanning and graph construction run on the remote host and the resulting snapshot is exported locally.

---

## `mcpm-tools mods dep-graph view`

Scan a directory live and display forward or reverse dependency trees according to filter rules. To inspect a saved snapshot file or piped snapshot offline, see [`mcpm-tools mods dep-graph view -i`](#mcpm-tools-mods-dep-graph-view--i).

```text
mcpm-tools mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### Options

| Option | Description |
| --- | --- |
| `[LOADER:MODID]...` | Root nodes to inspect (for example `fabric:sodium`); repeatable; when omitted, displays all nodes with candidates |
| `-d`, `--directory <DIR>` | Mod directory to scan live; defaults to `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification (`forge`, `neoforge`, `fabric`) |
| `--include-disabled` | Include `.jar.disabled` files in the live graph |
| `--external <LOADER:MODID[:VERSION]>` | Add an external runtime component; repeatable |
| `--parallelism <COUNT>` | Maximum concurrent identifications (long flag only; `-p` is `--problem`) |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache behavior |
| `-R`, `--reverse` | Reverse mode: follow incoming edges to show upstream mods that depend on each target node |
| `-S`, `--ignore-isolated-root` | Hide isolated roots with no visible children (alias `--iir`), except selected duplicate top-level mods |
| `-g`, `--ignore <MOD>` | Ignore adjacent mods matching `loader:id`, `:id`, or `id`; repeatable |
| `-G`, `--ignores <MODS>` | Comma-separated ignore list merged with `--ignore` |
| `-X`, `--no-default-ignores` | Disable the default `minecraft` ignore entry while keeping explicit ignores |
| `-t`, `--type <TYPE>` | Relation kinds to display: `required`, `optional`, `recommended`, `suggested`, `breaks`/`break`, `conflicts`/`conflict`; repeatable; replaces the default set |
| `-T`, `--types <TYPES>` | Comma-separated relation kinds merged with `--type` |
| `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | Filter edges of a relation kind by match state (`matched`, `unmatched`, `unknown`, or `all`); last rule per kind wins |
| `-p`, `--problem` | Show only dependency/conflict problems and duplicate top-level mods; includes `minecraft` checks and hides unrelated isolated roots |
| `--duplicate-primary` | Select duplicate top-level mods and their context paths, unioned with `--rule`; mutually exclusive with `--no-duplicate-primary` |
| `--no-duplicate-primary` | Disable duplicate top-level mod selection (overriding `--problem`), while keeping duplicate tags on already-visible nodes |

See [README](../README.md) for global options.

### Examples

```sh
# View all dependency problem trees in a directory live
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p

# View the reverse dependency tree for a specific mod
mcpm-tools mods dep-graph view -d ./mods fabric:fabric-api -R

# Show multiple relation kinds and hide isolated roots
mcpm-tools mods dep-graph view -d ./mods -T required,optional,breaks,conflicts -S

# Output filtered recursive JSON dependency trees
mcpm-tools mods dep-graph view -d ./mods -p --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented tree showing dependency relations and candidate states |
| `json` | `--json` / `--format json` | JSON object containing recursive `children` trees |

### Output format

#### Console

Displays each root node and its descendants as an indented tree, printing an identification notice once at the top if any loader attempts failed:

```text
Identification: incomplete (1 failed loader attempts)
[fabric:iris]@1.8.0
├─── (required)[sodium] [no candidate] >=0.6.0
└─── (required)[cloth-config] [2 candidates] *
     ├─── [primary @15.0.140] [matched]
     └─── [external] [unknown]
```

Node markers:
- `[no candidate]`: No candidate exists in the graph.
- `[duplicate primary: N]`: Multiple enabled top-level declarations share the same `(loader, modid)`.
- `[shared]`: Node already expanded at a shallower level in forward view.
- `[cycle]`: Edge pointing back to an ancestor in the current path.
- `[matched]` / `[unmatched]` / `[unknown]`: Candidate match markers appended in redirected output.

#### JSON

Schema (`Dependency` is defined in [`mods info`](info.md#json)):

```ts
type DepGraphViewOutput = {
  reverse: boolean;
  identification_failures: number;
  trees: TreeItem[];
};

type CandidateView =
  | { kind: "external"; version: string | null }
  | { kind: "primary"; version: string }
  | { kind: "nested"; version: string };

type TreeItem =
  | {
      kind: "node";
      identifier: {
        loader: string;
        id: string;
      };
      root: boolean;
      candidates:
        | { kind: "missing" }
        | { kind: "one"; candidate: CandidateView }
        | { kind: "multiple"; count: number };
      duplicate_primary: number | null;
      relation: Dependency | null;
      state: "matched" | "unmatched" | "unknown" | null;
      folded: "cycle" | "shared" | null;
      children: TreeItem[];
    }
  | {
      kind: "candidate";
      candidate: CandidateView;
      relation: Dependency | null;
      state: "matched" | "unmatched" | "unknown" | null;
      children: TreeItem[];
    };
```

Example:

```json
{
  "reverse": false,
  "identification_failures": 0,
  "trees": [
    {
      "kind": "node",
      "identifier": {
        "loader": "fabric",
        "id": "sodium"
      },
      "root": true,
      "candidates": {
        "kind": "one",
        "candidate": {
          "kind": "primary",
          "version": "0.6.0"
        }
      },
      "duplicate_primary": null,
      "relation": null,
      "state": null,
      "folded": null,
      "children": []
    }
  ]
}
```

### Notes

- **Default relations and ignores**: Without `-t` / `-T`, displays `required`, `breaks`, and `conflicts` and ignores `minecraft` by default. Explicitly queried root nodes are always retained.
- **Forward vs. reverse expansion**: In forward view, each node expands once at its shallowest depth and later references are marked `[shared]`. Reverse view (`-R`) expands incoming paths fully, using `parent:` edge labels to indicate the source mod's constraint on its parent node.

---

## `mcpm-tools mods dep-graph view -i`

Read and filter a locally saved dependency graph snapshot file or stdin offline without scanning a mod directory.

```text
mcpm-tools mods dep-graph view -i <FILE> [OPTIONS] [LOADER:MODID]...
```

### Options

| Option | Description |
| --- | --- |
| `-i`, `--from-file <FILE>` | Read a local dependency graph JSON snapshot offline (alias `--input`); pass `-` to read from stdin |
| `[LOADER:MODID]...` | Root nodes to inspect (for example `fabric:sodium`); when omitted, displays all nodes with candidates |
| `-R`, `--reverse` | Reverse mode: follow incoming edges to show upstream mods that depend on each target node |
| `-S`, `--ignore-isolated-root` | Hide isolated roots with no visible children (alias `--iir`) |
| `-g`, `--ignore <MOD>` / `-G`, `--ignores <MODS>` / `-X`, `--no-default-ignores` | Control ignored adjacent mods |
| `-t`, `--type <TYPE>` / `-T`, `--types <TYPES>` / `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | Filter displayed relation kinds and match states |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | Filter dependency problems and duplicate top-level mods |

Offline mode is mutually exclusive with `--ssh` and live graph options (`-d`, `-l`, `-L`, `--no-cache`, `--cache-dir`, `--include-disabled`, `--external`, `--parallelism`).

### Examples

```sh
# Inspect problem trees from a saved snapshot file
mcpm-tools mods dep-graph view -i graph.json -p

# Explicitly read a snapshot from stdin and output JSON
cat graph.json | mcpm-tools mods dep-graph view -i - --problem --json

# Implicit offline mode from a pipeline (no live options or --ssh, non-empty stdin snapshot)
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph view fabric:sodium -R
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented tree showing dependency relations |
| `json` | `--json` / `--format json` | Same `DepGraphViewOutput` JSON object as live mode |

### Output format

#### Console

Matches the output format of live [`dep-graph view`](#console-1):

```text
[fabric:sodium]@0.6.0
└─── (required)[fabric-api]@0.105.0 >=0.100.0
```

#### JSON

Uses the same `DepGraphViewOutput` schema as live [`dep-graph view`](#json-1):

```ts
type DepGraphOfflineViewOutput = DepGraphViewOutput;
```

```json
{
  "reverse": false,
  "identification_failures": 0,
  "trees": [
    {
      "kind": "node",
      "identifier": {
        "loader": "fabric",
        "id": "sodium"
      },
      "root": true,
      "candidates": {
        "kind": "one",
        "candidate": {
          "kind": "primary",
          "version": "0.6.0"
        }
      },
      "duplicate_primary": null,
      "relation": null,
      "state": null,
      "folded": null,
      "children": []
    }
  ]
}
```

### Notes

- **Automatic pipeline offline mode**: Even when `-i` is omitted, if no live graph flags or `--ssh` are passed and redirected stdin contains non-empty data, the command automatically reads the graph JSON from stdin in offline mode.

---

## `mcpm-tools mods dep-graph stats`

Validate a locally saved dependency graph JSON snapshot offline and summarize node, candidate, edge, and identification failure counts.

```text
mcpm-tools mods dep-graph stats [OPTIONS] [FILE]
```

### Options

| Option | Description |
| --- | --- |
| `[FILE]` | Locally saved graph JSON file; omit or pass `-` to read from stdin |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` | Comma-separated **TSV** columns merged with `--column` |
| `--column <COLUMN>` | Select a single **TSV** column; repeatable |

See [README](../README.md) for global options (runs offline locally and does not accept `--ssh`).

### Examples

```sh
# Summarize a local snapshot file
mcpm-tools mods dep-graph stats graph.json

# Pipe from build and output TSV with headers
mcpm-tools mods dep-graph build ./mods | mcpm-tools mods dep-graph stats --tsv -H

# Output JSON statistics object
mcpm-tools mods dep-graph stats graph.json --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | 5-line statistics summary |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | Single-row, 7-column summary supporting `-H` and `--columns` / `--column` |
| `json` | `--json` / `--format json` | JSON object with 7 integer fields |

### Output format

#### Console

```text
Nodes: 5
Candidates: 4 (primary: 2, nested: 1, external: 1)
Edges: 3
Empty nodes: 1
Identification failures: 0
```

#### TSV

Outputs all 7 columns by default:

```text
nodes	primary	nested	external	edges	empty_nodes	identification_failures
5	2	1	1	3	1	0
```

| Column | Description |
| --- | --- |
| `nodes` | Total node count |
| `primary` | Top-level mod candidate count |
| `nested` | Nested mod candidate count |
| `external` | External runtime component candidate count |
| `edges` | Total dependency and conflict edge count |
| `empty_nodes` | Count of nodes with no candidates |
| `identification_failures` | Identification failure count |

#### JSON

Schema:

```ts
type DepGraphStatsOutput = {
  nodes: number;
  empty_nodes: number;
  external: number;
  primary: number;
  nested: number;
  edges: number;
  identification_failures: number;
};
```

Example:

```json
{
  "nodes": 5,
  "empty_nodes": 1,
  "external": 1,
  "primary": 2,
  "nested": 1,
  "edges": 3,
  "identification_failures": 0
}
```

### Notes

- **Input validation**: Omitting `[FILE]` when stdin is an interactive terminal or empty returns an error.
- **Total candidates**: Total candidates equals `primary + nested + external`.
