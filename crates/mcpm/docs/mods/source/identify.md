# Identify mods by content (`mcpm-tools mods source identify`)

Query configured remote platforms concurrently using content digests of files on the local machine or an `--ssh` remote host to identify their corresponding remote projects and release files. To select files by mod name or mod ID inside a registered server, see [`mcpm mods source identify`](../../server/mods/source/identify.md).

[简体中文](../../../docs-zh/mods/source/identify.md)

---

## `mcpm-tools mods source identify`

Identify local or remote mod archives by content hash digest, reusing valid identification records from the mod cache in read-only mode by default.

```text
mcpm-tools mods source identify [OPTIONS] [PATH]...
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]...` | Literal file paths to identify (resolved on the remote host with `--ssh`); redirected stdin appends one path per line |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing `sources.toml` defaults |
| `-f`, `--force` | Bypass read-only identification cache hits and re-query all selected remote sources |
| `-p`, `--parallelism <COUNT>` | Maximum files identified concurrently (positive integer, defaults to `10`); output preserves input order |
| `--cache-dir <PATH>` | Initialized mod cache directory on the execution host; mutually exclusive with `--no-cache` |
| `--no-cache` | Disable cache lookups for this run; mutually exclusive with `--cache-dir` |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <IPOJFABRSQCG>` | Single-letter column selection: default `IPOJFABRS` (first 9 columns); optional `Q`=query_status, `C`=cache_coverage, `G`=origin |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select output columns (supports `query-status` and `cache-coverage` aliases); merged with `-C` |

See [README](../../README.md) for global options.

### Examples

```sh
# Identify a single mod file
mcpm-tools mods source identify ./mods/create.jar

# Query multiple sources and files concurrently
mcpm-tools mods source identify --sources modrinth,curseforge -p 4 ./mods/a.jar ./mods/b.jar

# Force re-query with a specific API key
mcpm-tools mods source identify --source 'curseforge@KEY' -f ./mods/create.jar

# Batch identify via stdin and print TSV including optional diagnostic columns
printf '%s\n' ./mods/a.jar ./mods/b.jar | mcpm-tools mods source identify --tsv -H --columns path,source,project,id,status,query_status,cache_coverage,origin

# Output a JSON identification report
mcpm-tools mods source identify --json ./mods/create.jar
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
Path: ./mods/create.jar
Source: modrinth
Project ID: LNytGWDc
File ID: abc123
Filename: create-1.20.1.jar
Size: 12345678 bytes
Role: primary
Status: matched
```

In multi-column output, empty detail fields are omitted for unmatched sources.

#### TSV

12 columns total, printing the first 9 by default (`index`, `path`, `source`, `project`, `id`, `filename`, `size`, `role`, `status`), with optional `query_status`, `cache_coverage`, and `origin`:

```text
index	path	source	project	id	filename	size	role	status
1	./mods/create.jar	modrinth	LNytGWDc	abc123	create-1.20.1.jar	12345678	primary	matched
```

| Letter | Column | Default | Description |
| --- | --- | --- | --- |
| `I` | `index` | Yes | 1-based input index |
| `P` | `path` | Yes | Input file path |
| `O` | `source` | Yes | Source ID |
| `J` | `project` | Yes | Matched platform project ID; empty string if unmatched |
| `F` | `id` | Yes | Matched platform file ID; empty string if unmatched |
| `A` | `filename` | Yes | Remote release filename; empty string if unmatched |
| `B` | `size` | Yes | Remote file size in bytes; empty string if unmatched |
| `R` | `role` | Yes | Release file role: `primary` / `additional`; empty string if unmatched |
| `S` | `status` | Yes | Identification status: `matched` / `unmatched` / `failed` / `skipped` |
| `Q` | `query_status` | No | Per-file query status: `success` / `partial_failed` / `failed` |
| `C` | `cache_coverage` | No | Cache coverage: `all` / `partial` / `none` |
| `G` | `origin` | No | Result origin for this source: `cache` / `query`; empty string if skipped |

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../cache.md#json)):

```ts
type SourceIdentifyOutput = {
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
      "path": "./mods/create.jar",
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

- **Multi-source concurrency and cache reuse**: Each file queries all selected sources concurrently and outputs results in input and source order. By default, the execution host's `~/.mcpm/cache/mods` (or `--cache-dir`) is queried in read-only mode, skipping remote requests on valid cache hits without writing misses back.
- **Partial failures**: Unmatched files report `unmatched` and complete normally. If a file cannot be read or a source request fails, remaining targets continue processing and the command exits with code `1`.
