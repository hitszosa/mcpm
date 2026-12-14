# Server dependency declarations (`mcpm mods deps`)

List direct dependency declarations, version constraints, sides, and source archive paths for selected mods in a registered server. This command displays static declarations only; for dependency health checks and dependency trees, see [`mcpm mods check`](check.md) and [`mcpm mods dep-graph`](dep-graph.md). For standalone directories, see [`mcpm-tools mods deps`](../../mods/deps.md).

[简体中文](../../../docs-zh/server/mods/deps.md)

---

## `mcpm mods deps`

Read metadata for selected mod files using the server's declared loader and output all direct dependency declarations.

```text
mcpm mods deps [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Inspect all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-p`, `--parallelism <COUNT>` | Concurrent file reads for `-a` and mod ID/name indexing; defaults to `10` |
| `--no-cache` | Skip read-only cache lookups and parse archives directly |
| `--path-style <STYLE>` | Source archive path display style: `full` (default), `inner`, or `outer` |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns (comma-separated or repeatable) |

See [README](../../README.md) for global options.

### Examples

```sh
# View dependency declarations for a specific server mod
mcpm mods deps -s ./server --modid create

# Output TSV with headers for all server mods
mcpm mods deps -s ./server -a --tsv -H

# Output JSON array and filter required dependencies
mcpm mods deps -s ./server -a --json | jq '.[] | select(.dep_kind == "required")'

# Extract selected columns only
mcpm mods deps -s ./server -a --tsv --columns modid,dep_kind,dep_modid,version_req
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Dependency entries grouped by file, loader, and mod |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | One row per dependency declaration; 9 default columns (11 selectable) |
| `json` | `--json` / `--format json` | JSON array with one object per dependency declaration |

### Output format

#### Console

```text
File: mods/sodium.jar

Loader: Fabric
  Mod: Sodium (sodium) 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: fabric-api: >=0.100.0 [side=client]
```

#### TSV

Supports 11 columns in total, printing the first 9 by default (`path`, `source`, `loader`, `modid`, `version`, `dep_kind`, `dep_modid`, `version_req`, `side`), with optional `ordering` and `reason`:

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	required	fabric-api	>=0.100.0	client
```

| Column | Default | Description |
| --- | --- | --- |
| `path` | Yes | Outer archive path |
| `source` | Yes | Archive path containing the declaration, formatted per `--path-style` |
| `loader` | Yes | Loader ID |
| `modid` | Yes | Declaring mod ID |
| `version` | Yes | Declaring mod version |
| `dep_kind` | Yes | `required` / `optional` / `recommended` / `suggested` / `breaks` / `conflicts` |
| `dep_modid` | Yes | Target dependency mod ID |
| `version_req` | Yes | Formatted version constraint |
| `side` | Yes | `client` / `server` / `both`; empty string if undeclared |
| `ordering` | No | `none` / `before_target` / `after_target`; empty string if undeclared |
| `reason` | No | Reason text declared in metadata; empty string if undeclared |

#### JSON

Schema (`VersionConstraint` is defined in [`mcpm-tools mods info`](../../mods/info.md#json)):

```ts
type ServerModsDepsOutput = DepItem[];

type DepItem = {
  path: string;
  filename: string;
  source: string[];
  loader: string;
  modid: string;
  name: string;
  version: string;
  dep_kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
  dep_modid: string;
  version_requirement: VersionConstraint;
  side: "client" | "server" | "both" | null;
  ordering: "none" | "before_target" | "after_target" | null;
  reason: string | null;
};
```

Example:

```json
[
  {
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "source": [],
    "loader": "fabric",
    "modid": "sodium",
    "name": "Sodium",
    "version": "0.6.0",
    "dep_kind": "required",
    "dep_modid": "fabric-api",
    "version_requirement": {
      "type": "compare",
      "value": {
        "operator": "greater_or_equal",
        "version": "0.100.0"
      }
    },
    "side": "client",
    "ordering": null,
    "reason": null
  }
]
```

### Notes

- **Mods without dependencies**: Mods with no declared dependencies produce no rows in TSV and no array elements in JSON. When 0 rows match, `-H` still prints the header line.
- **Partial failures**: If a file fails to parse, declarations from remaining files are still printed and the command exits with code `1`.
