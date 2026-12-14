# Mod cache (`mcpm-tools mods cache`)

Explicitly import selected mod archives into the content cache and optionally compute and persist loader metadata (`meta`) and remote source identification results (`ident`). For registered servers, see [`mcpm mods cache`](../server/mods/cache.md).

[简体中文](../../docs-zh/mods/cache.md)

---

## `mcpm-tools mods cache`

Deduplicate and import outer mod archives by content BLAKE3 digest, generating or refreshing loader metadata and remote source identification cache entries to accelerate subsequent queries and backups.

```text
mcpm-tools mods cache [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by file path, exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the target directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-d`, `--directory <PATH>` | Source directory for relative filenames, `modid`/`name` lookup, and `-a`; defaults to `.` |
| `--cache-dir <PATH>` | Target initialized cache directory; defaults to `~/.mcpm/cache/mods` (initialized automatically if absent or empty) |
| `--mode <MODE>` | Import mode for new objects: `copy` (default), `hard-link` (require hard link), or `prefer-hard-link` (hard link when supported, otherwise copy) |
| `--metas <METAS>` / `--meta <META>` | Metadata categories to compute: `meta` (loader metadata), `ident` (remote source matching); both enabled by default; explicit values override the default |
| `--no-metas` | Import archive content only without computing metadata; mutually exclusive with `--metas` and `--meta` |
| `--sources <SOURCES>` / `--source <SOURCE>` | Remote sources queried during `ident` (for example `modrinth`, `curseforge`, `curseforge@KEY`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders identified during `meta` (`forge`, `neoforge`, `fabric`) |
| `-f`, `--force` | Recompute selected categories even when valid cache entries already exist |
| `-p`, `--parallelism <COUNT>` | Maximum files scanned, imported, and identified concurrently; defaults to `10` |
| `--details` | Print per-file details in **Console** mode (**JSON** always includes full per-file records) |

See [README](../README.md) for global options.

### Examples

```sh
# Cache archive contents, loader metadata, and remote source identification for a directory
mcpm-tools mods cache -d ./mods -a -p 4

# Compute loader metadata only and display per-file details
mcpm-tools mods cache -d ./mods -a --metas meta --details

# Force-refresh Modrinth identification for one file and output JSON
mcpm-tools mods cache ./mods/sodium.jar --meta ident --source modrinth -f --json

# Import archive contents only without metadata or network lookups
mcpm-tools mods cache -d ./mods -a --no-metas

# Cache mods on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods cache -d /srv/mods -a --details
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Prints stage completion notices and a summary line; `--details` adds per-file blocks |
| `json` | `--json` / `--format json` | Single JSON object containing `files`, `selection_errors`, and `summary` |

### Output format

#### Console

On a terminal, prints stage completion lines and a summary (plus per-file blocks with `--details`):

```text
File: mods/sodium.jar
  BLAKE3: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  Object: added
  Method: copy
  Overall result: success
  Identification result: success
  Metadata: available
  Identification (modrinth): matched

1 files · 1 objects added · 0 objects reused · 0 files failed · 0 files partially failed · 0 selection failures
```

When stdout is redirected, the summary line is comma-separated:

```text
Summary: 1 files, 1 objects added, 0 objects reused, 0 failed, 0 partial_failed, 0 selection_failures
```

#### JSON

Schema:

```ts
type ModsCacheOutput = {
  files: CacheFileRecord[];
  selection_errors: ErrorObject[];
  summary: {
    files: number;
    failed_files: number;
    partial_failed_files: number;
    selection_failures: number;
    objects_added: number;
    objects_reused: number;
  };
};

type CacheFileRecord = {
  path: string;
  id: string | null;
  published: boolean | null;
  method: "copy" | "hard_link" | null;
  status: "available" | "not_found" | "unavailable" | null;
  reason: string | null;
  data_path: string | null;
  digest_path: string | null;
  metadata_requested: boolean;
  overall_status: "success" | "partial_failed" | "failed";
  query_status: "success" | "partial_failed" | "failed" | null;
  cache_coverage: "all" | "partial" | "none" | null;
  identification: {
    sources: {
      source: string;
      cache_id: string | null;
      resolution: {
        kind: "cached" | "queried" | "failed" | "skipped";
        file: FileMatch | null;
        error: ErrorObject | null;
      };
    }[];
  } | null;
  failed_stage: "import" | "metadata" | "ident" | null;
  error: ErrorObject | null;
  identification_error: ErrorObject | null;
  publication_errors: {
    source: string | null;
    error: ErrorObject;
  }[];
};

type FileMatch = {
  source: string;
  project_id: string;
  file_id: string;
  filename: string;
  size: number;
  role: "primary" | "additional";
  hashes: {
    algorithm: "sha1" | "sha256" | "sha512" | "md5";
    value: string;
  }[];
};

type ErrorObject = {
  remote: boolean;
  message: string;
  causes: string[];
  branches: ErrorBranch[];
  tips: string[];
};

type ErrorBranch = {
  message: string;
  causes: string[];
  branches: ErrorBranch[];
};
```

Example:

```json
{
  "files": [
    {
      "path": "mods/sodium.jar",
      "id": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "published": true,
      "method": "copy",
      "status": "available",
      "reason": null,
      "data_path": "/home/user/.mcpm/cache/mods/objects/01/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "digest_path": "/home/user/.mcpm/cache/mods/meta/01/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "metadata_requested": true,
      "overall_status": "success",
      "query_status": "success",
      "cache_coverage": "none",
      "identification": {
        "sources": [
          {
            "source": "modrinth",
            "cache_id": "modrinth",
            "resolution": {
              "kind": "queried",
              "file": {
                "source": "modrinth",
                "project_id": "AANobbMI",
                "file_id": "yaoBL9D9",
                "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
                "size": 524288,
                "role": "primary",
                "hashes": [
                  {
                    "algorithm": "sha1",
                    "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
                  }
                ]
              },
              "error": null
            }
          }
        ]
      },
      "failed_stage": null,
      "error": null,
      "identification_error": null,
      "publication_errors": []
    }
  ],
  "selection_errors": [],
  "summary": {
    "files": 1,
    "failed_files": 0,
    "partial_failed_files": 0,
    "selection_failures": 0,
    "objects_added": 1,
    "objects_reused": 0
  }
}
```

### Notes

- **Whole-archive deduplication and hard links**: Even when selected by a nested mod's ID or name, the entire outer JAR is imported. Objects are deduplicated by content BLAKE3 digest and reused if already present. When importing new objects with `hard-link` or `prefer-hard-link`, the cache applies read-only protection shared with the source file; replace files by writing a new filename rather than overwriting in place.
- **Independent reuse and refresh**: `meta` and `ident` are stored and reused independently. When every requested item hits valid cache entries without `-f`, no network requests are sent. Only verified remote matches are persisted; unmatched files complete normally without writing an `ident` entry.
- **Partial failures**: If any file, stage, or selection fails, remaining files continue processing, completed writes are preserved, and the command exits with code `1`. Console writes errors to `stderr`; JSON records all errors inside the `stdout` object. For tabular inspection of cached objects, use `mcpm-tools cache list --tsv`.
