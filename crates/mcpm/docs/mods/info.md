# Mod info (`mcpm-tools mods info`)

Inspect metadata, enabled status, nested archive declarations, and dependency lists for one or more mod files. For registered servers, see [`mcpm mods info`](../server/mods/info.md).

[简体中文](../../docs-zh/mods/info.md)

---

## `mcpm-tools mods info`

Select mod files by path, mod ID, display name, or `-a` / `--all`, and print full loader declarations, nested archive entries, and dependency constraints.

```text
mcpm-tools mods info [OPTIONS] [INPUT]...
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

See [README](../README.md) for global options.

### Examples

```sh
# Inspect full metadata for a single mod file
mcpm-tools mods info ./mods/sodium.jar

# Query by mod ID in a specific directory
mcpm-tools mods info -d ./mods --modid fabric-api -l fabric

# Output JSON for all mods in a directory and extract IDs and versions
mcpm-tools mods info -d ./mods -a --json | jq -r '.[].metadata[].records[].info | "\(.modid)\t\(.version)"'

# Query on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods info -d /srv/mods --modid create
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented metadata and dependency listings grouped by file, loader, and nested declaration |
| `json` | `--json` / `--format json` | JSON array containing complete per-file metadata |

### Output format

#### Console

Displays path, enabled status, optional identification failure notice, loader declarations, and dependency entries per file, separated by blank lines, followed by filter counts and a cache hit summary:

```text
File: mods/sodium.jar
Status: enabled

Loader: Fabric
  Name: Sodium
  ID: sodium
  Version: 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: minecraft: >=1.21.1
    required: fabric-api: >=0.100.0 [side=client]
```

When some loaders fail to identify a file, the file header includes `Identification: incomplete (failed loaders: ...)`. Even when `metadata` is empty, a file block is still printed if `failed_loaders` is non-empty.

#### JSON

Schema:

```ts
type InfoOutput = InfoFile[];

type InfoFile = {
  path: string;
  filename: string;
  enabled: boolean;
  metadata: {
    loader: string;
    loader_name: string;
    records: {
      info: {
        name: string;
        modid: string;
        version: string;
        dependencies: Dependency[];
      };
      source: string[];
    }[];
  }[];
  failed_loaders: string[];
};

type Dependency = {
  kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
  id: string;
  version_requirement: VersionConstraint;
  side: "client" | "server" | "both" | null;
  ordering: "none" | "before_target" | "after_target" | null;
  reason: string | null;
};

type VersionConstraint =
  | { type: "any" }
  | {
      type: "compare";
      value: {
        operator:
          | "equal"
          | "not_equal"
          | "greater"
          | "greater_or_equal"
          | "less"
          | "less_or_equal";
        version: string;
      };
    }
  | { type: "wildcard"; value: string }
  | { type: "caret"; value: string }
  | { type: "tilde"; value: string }
  | { type: "recommended"; value: string }
  | { type: "all"; value: VersionConstraint[] }
  | { type: "any_of"; value: VersionConstraint[] };
```

Example:

```json
[
  {
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "enabled": true,
    "metadata": [
      {
        "loader": "fabric",
        "loader_name": "Fabric",
        "records": [
          {
            "info": {
              "name": "Sodium",
              "modid": "sodium",
              "version": "0.6.0",
              "dependencies": [
                {
                  "kind": "required",
                  "id": "minecraft",
                  "version_requirement": {
                    "type": "compare",
                    "value": {
                      "operator": "greater_or_equal",
                      "version": "1.21.1"
                    }
                  },
                  "side": null,
                  "ordering": null,
                  "reason": null
                }
              ]
            },
            "source": []
          }
        ]
      }
    ],
    "failed_loaders": []
  }
]
```

### Notes

- **Empty input**: At least one target must be specified via positional arguments, explicit flags, non-empty stdin, or `-a` / `--all`; otherwise the command prints usage guidance and exits with code `1`.
- **Unrecognized files**: Without loader filters, a file unrecognized by all loaders counts as a failure. With `-l` / `-L`, a file unrecognized by the selected loaders without parse errors is counted as filtered out.
- **Partial failures**: If a file or loader fails, remaining targets are still processed and printed, and the command exits with code `1`. For tabular views, use [`mods list --tsv`](list.md) or [`mods deps --tsv`](deps.md).
