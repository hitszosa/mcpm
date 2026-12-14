# Server mod cache (`mcpm mods cache`)

Explicitly import mod archives from a registered server's `mods/` directory using the server's declared loader, and generate or refresh loader metadata (`meta`) and remote source identification (`ident`) cache entries. For standalone directories, see [`mcpm-tools mods cache`](../../mods/cache.md).

[简体中文](../../../docs-zh/server/mods/cache.md)

---

## `mcpm mods cache`

Deduplicate and import selected outer mod archives from the server by content BLAKE3 digest, computing or refreshing selected metadata categories.

```text
mcpm mods cache [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `--mode <MODE>` | Import mode for new objects: `copy` (default), `hard-link`, or `prefer-hard-link` |
| `--metas <METAS>` / `--meta <META>` | Metadata categories to compute: `meta`, `ident` (both enabled by default; explicit values override the default) |
| `--no-metas` | Import archive content only without computing metadata; mutually exclusive with `--metas` and `--meta` |
| `--sources <SOURCES>` / `--source <SOURCE>` | Remote sources queried during `ident` (for example `modrinth`, `curseforge`, `curseforge@KEY`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-f`, `--force` | Recompute selected categories even when valid cache entries already exist |
| `-p`, `--parallelism <COUNT>` | Maximum files scanned, imported, and identified concurrently; defaults to `10` |
| `--details` | Print per-file details in **Console** mode (**JSON** always includes per-file records) |

See [README](../../README.md) for global options.

### Examples

```sh
# Cache archives, loader metadata, and remote identification for all server mods
mcpm mods cache -s ./server -a -p 4

# Compute loader metadata only for one mod with per-file details
mcpm mods cache -s ./server --modid create --metas meta --details

# Output a JSON report
mcpm mods cache -s ./server -a --json

# Force-refresh mod cache on a remote server
mcpm --ssh 'ssh user@host' mods cache -s /srv/minecraft -a -f
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Prints stage completion notices and a summary line; `--details` adds per-file records |
| `json` | `--json` / `--format json` | Single JSON object containing `files`, `selection_errors`, and `summary` |

### Output format

#### Console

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

#### JSON

Schema (`CacheFileRecord`, `FileMatch`, and `ErrorObject` are defined in [`mcpm-tools mods cache`](../../mods/cache.md#json)):

```ts
type ServerModsCacheOutput = {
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
      "query_status": null,
      "cache_coverage": null,
      "identification": null,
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

- **Server scope and loader**: Computes metadata only for the server's declared loader and always imports complete outer archives deduplicated by BLAKE3 digest. With `--ssh` or a registered Remote workspace, file reads, cache writes, remote requests, and API keys execute on the target host.
- **Partial failures**: If any file, stage, or selection fails, remaining files continue processing, completed writes are preserved, and the command exits with code `1`.
