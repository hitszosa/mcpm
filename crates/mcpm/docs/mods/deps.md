# Dependency declarations (`mcpm-tools mods deps`)

List direct dependency declarations, version constraints, sides, and source archive paths for each recognized mod in one or more mod files. This command shows static declarations only; for dependency health checks or dependency trees, see [`mods check`](check.md) and [`mods dep-graph`](dep-graph.md). For registered servers, see [`mcpm mods deps`](../server/mods/deps.md).

[简体中文](../../docs-zh/mods/deps.md)

---

## `mcpm-tools mods deps`

Parse loader metadata for selected mod files and output all direct dependency declarations grouped by file, loader, and mod.

```text
mcpm-tools mods deps [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` | Match by file path only; repeatable |
| `--modid <MODID>` | Match by exact mod ID only; repeatable |
| `--name <NAME>` | Match by exact display name only; repeatable |
| `-a`, `--all` | Inspect all `.jar` and `.jar.disabled` files in the target directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-d`, `--directory <PATH>` | Target directory for relative filenames, `modid`/`name` lookup, and `-a`; defaults to `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification (`forge`, `neoforge`, `fabric`) |
| `-p`, `--parallelism <COUNT>` | Concurrent file reads for `-a` and mod ID/name indexing; defaults to `10` |
| `--no-cache` | Skip read-only cache lookups and parse archives directly |
| `--cache-dir <PATH>` | Use an initialized custom cache directory; mutually exclusive with `--no-cache` |
| `--path-style <STYLE>` | Source archive path display style: `full` (default), `inner`, or `outer` |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` | Comma-separated **TSV** columns merged with `--column` |
| `--column <COLUMN>` | Select a single **TSV** column; repeatable |

See [README](../README.md) for global options.

### Examples

```sh
# View direct dependency declarations for a single mod
mcpm-tools mods deps ./mods/create.jar

# Output TSV with headers for all mods in a directory
mcpm-tools mods deps -d ./mods -a --tsv -H

# Extract selected columns and bypass cache
mcpm-tools mods deps ./mods/example.jar --no-cache --tsv --columns modid,dep_kind,dep_modid,version_req

# Output JSON array and filter required dependencies
mcpm-tools mods deps -d ./mods -a --json | jq '.[] | select(.dep_kind == "required")'

# Query on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods deps -d /srv/mods --modid create --tsv -H
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Dependency entries grouped by file, loader, and mod |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | One row per dependency declaration; 9 default columns (11 selectable) |
| `json` | `--json` / `--format json` | JSON array with one object per dependency declaration |

### Output format

#### Console

Groups dependencies by outer file, loader, and mod; mods with no declared dependencies display `Dependencies: none declared`:

```text
File: mods/sodium.jar

Loader: Fabric
  Mod: Sodium (sodium) 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: fabric-api: >=0.100.0 [side=client; ordering=after target]
    breaks: legacy: *
```

#### TSV

Supports 11 columns in total, printing the first 9 by default. Use `--columns` / `--column` to include `ordering` and `reason` or select any subset:

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	required	fabric-api	>=0.100.0	client
mods/sodium.jar	mods/sodium.jar	fabric	sodium	0.6.0	breaks	legacy	*	
```

| Column | Default | Description |
| --- | --- | --- |
| `path` | Yes | Outer archive path |
| `source` | Yes | Archive path containing the declaration, formatted per `--path-style` |
| `loader` | Yes | Lowercase loader ID (`forge`, `neoforge`, `fabric`) |
| `modid` | Yes | Declaring mod ID |
| `version` | Yes | Declaring mod version |
| `dep_kind` | Yes | Dependency kind: `required` / `optional` / `recommended` / `suggested` / `breaks` / `conflicts` |
| `dep_modid` | Yes | Target dependency mod ID |
| `version_req` | Yes | Formatted version constraint (for example `*`, `>=1.20.1`, `(^1.0.0 && <2.0.0)`) |
| `side` | Yes | Environment restriction: `client` / `server` / `both`; empty string if undeclared |
| `ordering` | No | Load ordering: `none` / `before_target` / `after_target`; empty string if undeclared |
| `reason` | No | Reason text declared in metadata; empty string if undeclared |

#### JSON

Schema (`VersionConstraint` is defined in [`mods info`](info.md#json)):

```ts
type DepsOutput = DepItem[];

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

- **Mods without dependencies**: In TSV and JSON, mods that declare no dependencies produce no rows or array elements. When 0 rows match, `-H` still prints the header line.
- **Partial failures**: If a file or loader fails to parse, remaining files are still emitted and the command exits with code `1`. In JSON mode, `path` and `source` preserve their raw forms and are unaffected by `--path-style`.
