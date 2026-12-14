# Server mod info (`mcpm mods info`)

Inspect detailed metadata, enabled status, nested declarations, and dependency lists for selected mod files in a registered server's `mods/` directory. For standalone directories, see [`mcpm-tools mods info`](../../mods/info.md).

[简体中文](../../../docs-zh/server/mods/info.md)

---

## `mcpm mods info`

Parse selected mod files using the server's declared loader and output full metadata, nested archive entries, and dependency constraints.

```text
mcpm mods info [OPTIONS] [INPUT]...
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

See [README](../../README.md) for global options.

### Examples

```sh
# Inspect metadata for a specific mod by mod ID
mcpm mods info -s ./server --modid create

# Inspect all mods in the server
mcpm mods info -s ./server -a

# Output JSON array and extract all file paths
mcpm mods info -s ./server -a --json | jq -r '.[].path'

# Query a remote server over SSH
mcpm --ssh 'ssh user@host' mods info -s /srv/minecraft --modid sodium
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Indented metadata and dependency listings grouped by file, loader, and nested declaration |
| `json` | `--json` / `--format json` | JSON array containing complete per-file metadata |

### Output format

#### Console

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

#### JSON

Schema (`VersionConstraint` is defined in [`mcpm-tools mods info`](../../mods/info.md#json)):

```ts
type ServerModsInfoOutput = InfoFile[];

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
        dependencies: {
          kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
          id: string;
          version_requirement: VersionConstraint;
          side: "client" | "server" | "both" | null;
          ordering: "none" | "before_target" | "after_target" | null;
          reason: string | null;
        }[];
      };
      source: string[];
    }[];
  }[];
  failed_loaders: string[];
};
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

- **Empty input and partial failures**: At least one target or `-a` / `--all` is required. If an individual file fails to parse, remaining files are still printed and the command exits with code `1`.
- **Tabular alternatives**: For flat tabular output, use [`mcpm mods list --tsv`](list.md) or [`mcpm mods deps --tsv`](deps.md).
