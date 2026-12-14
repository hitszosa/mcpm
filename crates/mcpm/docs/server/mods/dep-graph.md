# Server dependency graph (`mcpm mods dep-graph`)

Build dependency graph snapshots for a registered server and inspect forward or reverse dependency trees live or offline. Server mode provides `build` and `view`; to compute offline node and edge statistics for a saved snapshot, use [`mcpm-tools mods dep-graph stats`](../../mods/dep-graph.md#mcpm-tools-mods-dep-graph-stats).

[简体中文](../../../docs-zh/server/mods/dep-graph.md)

---

## `mcpm mods dep-graph build`

Build the dependency graph on the target server host using the server's declared loader and runtime components, exporting a versioned JSON snapshot (`format_version: 2`) to a local file or `stdout`.

```text
mcpm mods dep-graph build [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `-o`, `--output <FILE>` | Write the graph JSON to a local file (overwriting if present); when omitted, writes to `stdout` when redirected or with `--json` |
| `--external <LOADER:MODID[:VERSION]>` | Append extra external runtime components; repeatable |
| `--include-disabled` | Include `.jar.disabled` files when building the graph |
| `-p`, `--parallelism <COUNT>` | Maximum mod files identified concurrently (positive integer) |
| `--no-cache` | Skip read-only cache lookups and parse files directly |

See [README](../../README.md) for global options.

### Examples

```sh
# Build a server dependency graph and save it to a local file
mcpm mods dep-graph build -s ./server -o graph.json

# Pipe directly into standalone dep-graph stats
mcpm mods dep-graph build -s ./server --no-cache | mcpm-tools mods dep-graph stats

# Write to a file and emit a JSON write receipt
mcpm mods dep-graph build -s ./server -o graph.json --json

# Build a remote server's dependency graph and save locally
mcpm --ssh 'ssh user@host' mods dep-graph build -s /srv/minecraft -o remote-graph.json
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

When redirected or piped without `-o`, writes the full dependency graph JSON snapshot to `stdout`. On an interactive terminal without `-o` and without `--json`, the command prompts you to pass `-o`, redirect stdout, or specify `--json`, and exits with code `1`.

#### JSON

Receipt schema when combined with `-o <FILE>`:

```ts
type ServerDepGraphBuildReceipt = {
  output: string;
  bytes: number;
  identification_failures: number;
};
```

Example:

```json
{
  "output": "graph.json",
  "bytes": 4096,
  "identification_failures": 0
}
```

When `-o` is omitted, `stdout` emits the versioned dependency graph snapshot JSON (`format_version: 2`).

### Notes

- **Automatic environment injection**: Automatically applies the registered server's loader, Minecraft version, and runtime components while still allowing extra `--external` components.

---

## `mcpm mods dep-graph view`

Inspect a registered server live and display forward or reverse dependency trees according to filter rules. To inspect a saved snapshot file or piped snapshot offline, see [`mcpm mods dep-graph view -i`](#mcpm-mods-dep-graph-view--i).

```text
mcpm mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

### Options

| Option | Description |
| --- | --- |
| `[LOADER:MODID]...` | Root nodes to inspect (for example `fabric:sodium`); when omitted, displays all nodes with candidates |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--include-disabled` | Include `.jar.disabled` files in the live graph |
| `--external <LOADER:MODID[:VERSION]>` | Append extra external runtime components; repeatable |
| `--parallelism <COUNT>` | Maximum concurrent identifications (long flag only; `-p` is `--problem`) |
| `--no-cache` | Skip read-only cache lookups and parse files directly |
| `-R`, `--reverse` | Reverse mode: follow incoming edges to show upstream mods that depend on each target node |
| `-S`, `--ignore-isolated-root` | Hide isolated roots with no visible children (alias `--iir`) |
| `-g`, `--ignore <MOD>` / `-G`, `--ignores <MODS>` / `-X`, `--no-default-ignores` | Control ignored adjacent mods (`minecraft` is ignored by default) |
| `-t`, `--type <TYPE>` / `-T`, `--types <TYPES>` / `-r`, `--rule <TYPE:MATCH[,MATCH...]>` | Filter displayed relation kinds and match states |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | Filter dependency problems and duplicate top-level mods |

See [README](../../README.md) for global options.

### Examples

```sh
# View dependency problem trees for a server live
mcpm mods dep-graph view -s ./server -p

# View the reverse dependency tree for a specific mod
mcpm mods dep-graph view -s ./server fabric:fabric-api -R

# Output filtered recursive JSON dependency trees
mcpm mods dep-graph view -s ./server -p --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented tree showing dependency relations and candidate states |
| `json` | `--json` / `--format json` | JSON object containing recursive `children` trees |

### Output format

#### Console

```text
[fabric:iris]@1.8.0
└─── (required)[sodium] [no candidate] >=0.6.0
```

Node and candidate markers (`[no candidate]`, `[duplicate primary: N]`, `[shared]`, `[cycle]`, and `[matched]` / `[unmatched]` / `[unknown]` in redirected output) match [`mcpm-tools mods dep-graph view`](../../mods/dep-graph.md#console-1).

#### JSON

Schema (`Dependency` is defined in [`mcpm-tools mods info`](../../mods/info.md#json)):

```ts
type ServerDepGraphViewOutput = {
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

- **Default relation set**: Without `-t` / `-T`, displays `required`, `breaks`, and `conflicts` and ignores `minecraft`. With `-p` / `--problem`, `minecraft` is checked and unrelated isolated roots are hidden.

---

## `mcpm mods dep-graph view -i`

Read and filter a locally saved dependency graph snapshot file or stdin offline on the local machine.

```text
mcpm mods dep-graph view -i <FILE> [OPTIONS] [LOADER:MODID]...
```

### Options

| Option | Description |
| --- | --- |
| `-i`, `--from-file <FILE>` | Read a locally saved graph JSON snapshot offline (alias `--input`); pass `-` to read from stdin |
| `[LOADER:MODID]...` | Root nodes to inspect; when omitted, displays all nodes with candidates |
| `-R`, `--reverse` / `-S`, `--ignore-isolated-root` | Control reverse dependency perspective and hiding isolated roots |
| `-g`, `--ignore` / `-G`, `--ignores` / `-X`, `--no-default-ignores` | Control ignored adjacent mods |
| `-t`, `--type` / `-T`, `--types` / `-r`, `--rule` | Filter relation kinds and match states |
| `-p`, `--problem` / `--duplicate-primary` / `--no-duplicate-primary` | Filter dependency problems and duplicate top-level mods |

Offline mode is mutually exclusive with `--ssh` and live graph options (`-s`, `--no-cache`, `--include-disabled`, `--external`, `--parallelism`).

### Examples

```sh
# View problem trees from a saved snapshot offline and output JSON
mcpm mods dep-graph view -i graph.json --problem --json

# Implicit offline mode from a pipeline
mcpm mods dep-graph build -s ./server | mcpm mods dep-graph view -p
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented tree showing dependency relations |
| `json` | `--json` / `--format json` | Same `ServerDepGraphViewOutput` JSON object as live mode |

### Output format

#### Console

```text
[fabric:sodium]@0.6.0
└─── (required)[fabric-api]@0.105.0 >=0.100.0
```

#### JSON

Uses the same `ServerDepGraphViewOutput` schema as live [`dep-graph view`](#json-1):

```ts
type ServerDepGraphOfflineViewOutput = ServerDepGraphViewOutput;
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

- **Automatic pipeline offline mode**: When `-i` is omitted, no `-s`, `--ssh`, or other live flags are provided, and redirected stdin contains non-empty data, the command automatically reads the graph JSON from stdin in offline mode.
