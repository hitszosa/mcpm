# Identify server mods by content (`mcpm mods source identify`)

Query remote platforms concurrently using content digests of selected archives in a registered server's `mods/` directory to identify their corresponding remote projects and release files. To identify arbitrary literal paths directly, see [`mcpm-tools mods source identify`](../../../mods/source/identify.md).

[简体中文](../../../../docs-zh/server/mods/source/identify.md)

---

## `mcpm mods source identify`

Select mod archives in the server's `mods/` directory by filename, mod ID, display name, or `-a` / `--all`, and query all selected remote sources concurrently by file content hash.

```text
mcpm mods source identify [OPTIONS] [ITEM]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[ITEM]...` | Auto-matched queries resolved in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <PATH>` / `--modid <ID>` / `--name <NAME>` | Select by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <KIND>` | Controls how each redirected stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing defaults |
| `-f`, `--force` | Bypass read-only identification cache hits and re-query all selected remote sources |
| `-p`, `--parallelism <COUNT>` | Maximum files identified concurrently (defaults to `10`); output preserves selection order |
| `--no-cache` | Disable cache lookups for this run |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <IPOJFABRSQCG>` / `--columns <COLUMNS>` / `--column <COLUMN>` | Select output columns (first 9 by default; optional `query_status`, `cache_coverage`, `origin`) |

See [README](../../../README.md) for global options.

### Examples

```sh
# Identify all archives in the server's mods/ directory
mcpm mods source identify -s ./my-server -a

# Force re-query on Modrinth and CurseForge for a specific file
mcpm mods source identify create.jar --sources modrinth,curseforge -f

# Select by mod ID and print key columns only
mcpm mods source identify --modid create --source modrinth --columns path,source,project,id,status

# Batch identify by mod ID via stdin and print TSV with headers
printf '%s\n' create | mcpm mods source identify --input modid --tsv -H

# Output a JSON identification report
mcpm mods source identify -a --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Grouped `Label: value` blocks per source using the selected columns |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | One row per `(file, source)`; 9 default columns (12 selectable) |
| `json` | `--json` / `--format json` | Single JSON object containing `summary`, `diagnostics`, and nested `items` |

### Output format

#### Console

```text
Index: 1
Path: mods/create.jar
Source: modrinth
Project ID: LNytGWDc
File ID: abc123
Filename: create-1.20.1.jar
Size: 12345678 bytes
Role: primary
Status: matched
```

#### TSV

12 columns total, printing the first 9 by default (`index`, `path`, `source`, `project`, `id`, `filename`, `size`, `role`, `status`), with optional `query_status`, `cache_coverage`, and `origin`; see [`mcpm-tools mods source identify`](../../../mods/source/identify.md#tsv) for full column definitions:

```text
index	path	source	project	id	filename	size	role	status
1	mods/create.jar	modrinth	LNytGWDc	abc123	create-1.20.1.jar	12345678	primary	matched
```

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../../../mods/cache.md#json)):

```ts
type ServerSourceIdentifyOutput = {
  summary: {
    total: number;
    success: number;
    partial_failed: number;
    failed: number;
    preparation_failed: number;
    selection_failed: number;
  };
  diagnostics: ErrorObject[];
  items: {
    index: number;
    path: string;
    query_status: "success" | "partial_failed" | "failed" | null;
    cache_coverage: "all" | "partial" | "none" | null;
    error: ErrorObject | null;
    sources: {
      source: string;
      status: "matched" | "unmatched" | "failed" | "skipped";
      origin: "cache" | "query" | null;
      project_id: string | null;
      file_id: string | null;
      filename: string | null;
      size: number | null;
      role: "primary" | "additional" | null;
      hashes:
        | {
            algorithm: "sha1" | "sha256" | "sha512" | "md5";
            value: string;
          }[]
        | null;
      error: ErrorObject | null;
    }[];
  }[];
};
```

Example:

```json
{
  "summary": {
    "total": 1,
    "success": 1,
    "partial_failed": 0,
    "failed": 0,
    "preparation_failed": 0,
    "selection_failed": 0
  },
  "diagnostics": [],
  "items": [
    {
      "index": 1,
      "path": "mods/create.jar",
      "query_status": "success",
      "cache_coverage": "none",
      "error": null,
      "sources": [
        {
          "source": "modrinth",
          "status": "matched",
          "origin": "query",
          "project_id": "LNytGWDc",
          "file_id": "abc123",
          "filename": "create-1.20.1.jar",
          "size": 12345678,
          "role": "primary",
          "hashes": [
            {
              "algorithm": "sha1",
              "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
            }
          ],
          "error": null
        }
      ]
    }
  ]
}
```

### Notes

- **Content matching and deduplication**: Matching uses file content hashes without restricting by the server's Minecraft version or loader. Matching a nested mod declaration identifies its outer archive, and duplicate selections resolving to the same file are identified once. By default, the server environment's mod cache is queried in read-only mode.
- **Partial failures**: If any selection, file preparation, or source query fails, remaining targets continue processing and the command exits with code `1`.
