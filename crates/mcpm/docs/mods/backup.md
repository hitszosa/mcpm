# Mod file backups (`mcpm-tools mods backup`)

Create, apply, verify, checksum, compare, and delete read-only directory backups. Backups recursively include all regular files (including `.jar.disabled` and non-JAR files), omit empty directories, and resolve all paths on the execution host (local machine or `--ssh` remote host).

```text
mcpm-tools mods backup <create|apply|verify|checksum|verify-with|delete> [OPTIONS] ...
```

[简体中文](../../docs-zh/mods/backup.md)

---

## `mcpm-tools mods backup create`

Create a content-verified read-only directory backup containing `manifest.mcbackup` and an optional `data/` directory.

```text
mcpm-tools mods backup create [OPTIONS] <SOURCE> <BACKUP>
```

### Options

| Option | Description |
| --- | --- |
| `<SOURCE>` | Source directory to back up (must exist) |
| `<BACKUP>` | Destination backup directory (must be absent or empty, with an existing parent directory) |
| `--mode <MODE>` | How files are exported from the cache into the backup: `hard-link` (default), `copy`, or `prefer-hard-link`; mutually exclusive with `--cache-only` |
| `--cache-only` | Publish `manifest.mcbackup` only without exporting `data/`; restoration relies on cached content |
| `--cache-dir <PATH>` | Initialized content cache directory; defaults to `~/.mcpm/cache/mods` |
| `-p`, `--parallelism <COUNT>` | Maximum files processed concurrently per stage; defaults to `10` |
| `--details` | Print per-file path, BLAKE3, size, and transfer method in **Console** mode (**JSON** always includes `files`) |

See [README](../README.md) for global options.

### Examples

```sh
# Create a default hard-linked backup
mcpm-tools mods backup create ./mods ./backups/before-update

# Create a standalone copied backup with bounded concurrency
mcpm-tools mods backup create ./mods ./backups/portable --mode copy -p 4

# Create a manifest-only backup and output JSON
mcpm-tools mods backup create ./mods ./backups/manifest-only --cache-only --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Creation summary, checksum, and optional per-file details |
| `json` | `--json` / `--format json` | JSON object containing summary metrics and `files` array |

### Output format

#### Console

```text
The backup was created successfully.
  Destination: ./backups/before-update
  Files: 1
  Size: 120.69KiB (123584 bytes)
  Actual Size: 128B (128 bytes) (120.56KiB cached)
  Copied: 0
  Hard linked: 1
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

Passing `--details` appends per-file blocks (`File`, `BLAKE3`, `Size`, `Actual Size`, `Method`).

#### JSON

Schema:

```ts
type BackupCreateOutput = {
  operation: "create";
  storage: "full" | "cache_only";
  destination: string;
  cache_dir: string | null;
  checksum: string;
  file_count: number;
  manifest_size: number;
  size: number;
  actual_size: number;
  shared_size: number;
  copied: number;
  hard_linked: number;
  files: BackupFile[];
};

type BackupFile = {
  path: string;
  blake3: string;
  size: number;
  method: "copy" | "hard_link" | "cache_only";
  source: "backup" | "cache" | null;
};
```

Example:

```json
{
  "operation": "create",
  "storage": "full",
  "destination": "./backups/before-update",
  "cache_dir": null,
  "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "file_count": 1,
  "manifest_size": 128,
  "size": 123584,
  "actual_size": 128,
  "shared_size": 123456,
  "copied": 0,
  "hard_linked": 1,
  "files": [
    {
      "path": "sodium.jar",
      "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
      "size": 123456,
      "method": "hard_link",
      "source": "cache"
    }
  ]
}
```

### Notes

- **Source file permissions**: Source files are copied into the cache and verified first so permissions on independent source files remain unchanged. The source, backup, and cache directories must not overlap; symbolic links and special files are excluded.
- **Manifest-only backups (`--cache-only`)**: Referenced cache objects are still fully verified during creation. Console writes a cache dependency note to `stderr`; JSON represents this via `"storage": "cache_only"` and `cache_dir`.

---

## `mcpm-tools mods backup apply`

Verify a backup and restore its files to a target directory, falling back to the content cache by manifest BLAKE3 digest when some or all `data/` files are absent.

```text
mcpm-tools mods backup apply [OPTIONS] <BACKUP> <TARGET>
```

### Options

| Option | Description |
| --- | --- |
| `<BACKUP>` | Backup directory containing `manifest.mcbackup` |
| `<TARGET>` | Target directory to restore into (must be absent or empty unless `-f` is set; parent directory must exist) |
| `--cache-dir <PATH>` | Existing cache directory used for missing-file fallback; defaults to `~/.mcpm/cache/mods`; skipped when backup `data/` is complete |
| `--mode <MODE>` | How files are exported into the target directory: `copy` (default, writable files), `hard-link`, or `prefer-hard-link` |
| `-f`, `--force` | Replace a non-empty target directory completely after verification, removing extra files not in the backup |
| `-p`, `--parallelism <COUNT>` | Maximum files processed concurrently per stage; defaults to `10` |
| `--details` | Print per-file source and transfer method in **Console** mode (**JSON** always includes `files`) |

See [README](../README.md) for global options.

### Examples

```sh
# Restore a backup into a new or empty directory
mcpm-tools mods backup apply ./backups/before-update ./mods

# Verify and replace an existing mods directory
mcpm-tools mods backup apply ./backups/before-update ./mods -f

# Restore a manifest-only backup from a custom cache directory and output JSON
mcpm-tools mods backup apply ./backups/manifest-only ./mods --cache-dir ./cache --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Restoration summary, source counts (`From backup` / `From cache`), and optional per-file details |
| `json` | `--json` / `--format json` | JSON object containing restoration metrics and `files` array |

### Output format

#### Console

```text
The backup was applied successfully.
  Destination: ./mods
  Files: 1
  Size: 120.69KiB (123584 bytes)
  Actual Size: 120.69KiB (123584 bytes)
  From backup: 1
  From cache: 0
  Copied: 1
  Hard linked: 0
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

#### JSON

Schema (`BackupFile` is defined in [`create`](#json)):

```ts
type BackupApplyOutput = {
  operation: "apply";
  destination: string;
  checksum: string;
  file_count: number;
  manifest_size: number;
  size: number;
  actual_size: number;
  shared_size: number;
  copied: number;
  hard_linked: number;
  from_backup: number;
  from_cache: number;
  files: BackupFile[];
};
```

Example:

```json
{
  "operation": "apply",
  "destination": "./mods",
  "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "file_count": 1,
  "manifest_size": 128,
  "size": 123584,
  "actual_size": 123584,
  "shared_size": 0,
  "copied": 1,
  "hard_linked": 0,
  "from_backup": 1,
  "from_cache": 0,
  "files": [
    {
      "path": "sodium.jar",
      "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
      "size": 123456,
      "method": "copy",
      "source": "backup"
    }
  ]
}
```

### Notes

- **Cache fallback and staged publication**: Cache fallback applies only to missing backup files; corrupted, unreadable, invalid-type, or unlisted files cause an error. Restored files are verified in a sibling staging directory before publishing, rolling back the original directory on failure.

---

## `mcpm-tools mods backup verify`

Verify the manifest and `data/` integrity of one or more backup directories in read-only mode without accessing the cache or modifying disk state.

```text
mcpm-tools mods backup verify [OPTIONS] [BACKUP]...
```

### Options

| Option | Description |
| --- | --- |
| `[BACKUP]...` | Backup directory paths; redirected stdin appends one literal path per non-empty line (deduplicated preserving first occurrence); at least one is required |
| `-p`, `--parallelism <COUNT>` | Maximum files verified concurrently per backup; defaults to `10` |
| `--details` | Print per-file manifest records in **Console** mode (**JSON** always includes `files`) |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns (supports the `manifest-size` alias) |

See [README](../README.md) for global options.

### Examples

```sh
# Verify multiple backup directories
mcpm-tools mods backup verify ./backups/a ./backups/b -p 4

# Pass backup paths via stdin and output TSV with headers
printf '%s\n' './backups/a' './backups/b' | mcpm-tools mods backup verify --tsv -H

# Output a JSON verification report
mcpm-tools mods backup verify ./backups/a ./backups/b --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Per-backup verification status, file count, size, and checksum |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | One row per backup in input order; 5 default columns (7 selectable) |
| `json` | `--json` / `--format json` | JSON array in deduplicated input order |

### Output format

#### Console

```text
Backup: ./backups/a
  Status: valid
  Files: 1
  Size: 1.15MiB (1201770 bytes)
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef

Backup: ./backups/b
  Status: invalid
```

#### TSV

7 columns total, printing the first 5 by default (`backup`, `status`, `files`, `size`, `checksum`), with optional `manifest_size` and `error`:

```text
backup	status	files	size	checksum
./backups/a	valid	1	1201770	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
./backups/b	invalid			
```

| Column | Default | Description |
| --- | --- | --- |
| `backup` | Yes | Backup directory path |
| `status` | Yes | `valid` or `invalid` |
| `files` | Yes | File count; empty string on failure |
| `size` | Yes | Total bytes (`manifest_size` plus all file contents); empty string on failure |
| `checksum` | Yes | 64-character lowercase hexadecimal BLAKE3 manifest checksum; empty string on failure |
| `manifest_size` | No | Manifest file size in bytes; empty string on failure |
| `error` | No | Single-line error chain on failure; empty string when valid |

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](cache.md#json)):

```ts
type BackupVerifyOutput = BackupVerifyItem[];

type BackupVerifyItem = {
  backup: string;
  status: "valid" | "invalid";
  file_count: number | null;
  manifest_size: number | null;
  size: number | null;
  checksum: string | null;
  files: FileRecord[] | null;
  error: ErrorObject | null;
};

type FileRecord = {
  path: string;
  blake3: string;
  size: number;
};
```

Example:

```json
[
  {
    "backup": "./backups/a",
    "status": "valid",
    "file_count": 1,
    "manifest_size": 218,
    "size": 1201770,
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "files": [
      {
        "path": "sodium.jar",
        "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "size": 1201552
      }
    ],
    "error": null
  },
  {
    "backup": "./backups/b",
    "status": "invalid",
    "file_count": null,
    "manifest_size": null,
    "size": null,
    "checksum": null,
    "files": null,
    "error": {
      "remote": false,
      "message": "failed to verify backup \"./backups/b\"",
      "causes": ["backup manifest does not exist"],
      "branches": [],
      "tips": []
    }
  }
]
```

### Notes

- **Verification criteria**: Validates the manifest and complete `data/` file set, sizes, and BLAKE3 digests. Non-empty `--cache-only` backups report `invalid` because `data/` is absent.
- **Partial failures**: Continues verifying remaining backups after a failure, prints the full report, and exits with code `1`. Passing no paths exits with code `2`.

---

## `mcpm-tools mods backup checksum`

Compute a 64-character BLAKE3 semantic digest for one or more directories using the same rules as backup manifests, without creating a backup or accessing the cache.

```text
mcpm-tools mods backup checksum [OPTIONS] [DIRECTORY]...
```

### Options

| Option | Description |
| --- | --- |
| `[DIRECTORY]...` | Directory paths; redirected stdin appends one literal path per non-empty line (deduplicated preserving first occurrence); at least one is required |
| `-p`, `--parallelism <COUNT>` | Maximum files hashed concurrently per directory; defaults to `10` |
| `--details` | Print per-file records in **Console** mode (**JSON** always includes `files`) |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns |

See [README](../README.md) for global options.

### Examples

```sh
# Compute backup-compatible checksums for one or more directories
mcpm-tools mods backup checksum ./mods ./another-mods

# Compute checksums via stdin and output TSV with headers
printf '%s\n' './mods' './another-mods' | mcpm-tools mods backup checksum --tsv -H

# Output a JSON array
mcpm-tools mods backup checksum ./mods --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Per-directory status, checksum, file count, and content size |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 2 default columns (6 selectable) |
| `json` | `--json` / `--format json` | JSON array in deduplicated input order |

### Output format

#### Console

```text
Directory: ./mods
  Status: ok
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  Files: 1
  Size: 1.15MiB (1201552 bytes)
```

#### TSV

6 columns total, printing the first 2 by default (`directory`, `checksum`), with optional `status`, `files`, `size`, and `error`:

```text
directory	checksum
./mods	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

| Column | Default | Description |
| --- | --- | --- |
| `directory` | Yes | Directory path |
| `checksum` | Yes | 64-character lowercase hexadecimal BLAKE3 digest; empty string on failure |
| `status` | No | `ok` or `failed` |
| `files` | No | Total regular file count; empty string on failure |
| `size` | No | Total content bytes; empty string on failure |
| `error` | No | Single-line error chain on failure; empty string on success |

#### JSON

Schema (`FileRecord` is defined in [`verify`](#json-2), `ErrorObject` in [`mods cache`](cache.md#json)):

```ts
type BackupChecksumOutput = BackupChecksumItem[];

type BackupChecksumItem = {
  directory: string;
  status: "ok" | "failed";
  checksum: string | null;
  file_count: number | null;
  size: number | null;
  files: FileRecord[] | null;
  error: ErrorObject | null;
};
```

Example:

```json
[
  {
    "directory": "./mods",
    "status": "ok",
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "file_count": 1,
    "size": 1201552,
    "files": [
      {
        "path": "sodium.jar",
        "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "size": 1201552
      }
    ],
    "error": null
  }
]
```

### Notes

- **Hashing rules**: Path separators are normalized to `/`, empty directories are ignored, and symbolic links or special files cause that directory to fail. Remaining directories continue processing and the command exits with code `1` if any directory fails.

---

## `mcpm-tools mods backup verify-with`

Compute a directory's digest once and compare it against one or more backup manifests or expected 64-character checksums.

```text
mcpm-tools mods backup verify-with [OPTIONS] <MODS_DIR>
```

### Options

| Option | Description |
| --- | --- |
| `<MODS_DIR>` | Directory path to compare |
| `--backup <BACKUP>` / `--backups <BACKUPS>` | Backup directories to compare against (repeatable or comma-separated; reads manifest only) |
| `--checksum <CHECKSUM>` / `--checksums <CHECKSUMS>` | Expected 64-character lowercase hexadecimal digests (repeatable or comma-separated) |
| `--input <TYPE>` | Target type for redirected stdin lines: `backup` or `checksum`; required when stdin is non-empty |
| `-p`, `--parallelism <COUNT>` | Maximum files hashed concurrently for the directory; defaults to `10` |
| `--details` | List all directory file records in **Console** mode |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns (supports `target-type`, `expected-checksum`, `actual-checksum` aliases) |

See [README](../README.md) for global options.

### Examples

```sh
# Compare against a backup manifest with file-level diffs
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update

# Compare against an expected checksum
mcpm-tools mods backup verify-with ./mods --checksum 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef

# Pipe checksum output directly into verify-with
mcpm-tools mods backup checksum ./mods --tsv | cut -f2 | mcpm-tools mods backup verify-with ./another-mods --input checksum

# Output a JSON comparison report
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Per-target match status, checksums, and backup file differences |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 6 default columns (10 selectable) |
| `json` | `--json` / `--format json` | JSON array in target order |

### Output format

#### Console

```text
Target (backup): ./backups/before-update
  Directory: ./mods
  Status: mismatch
  Expected checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
  Actual checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
  Missing: old.jar
```

When comparing against a backup manifest yields differences, entries are listed under `Missing`, `Unexpected`, and `Changed` (showing expected and actual sizes and BLAKE3 digests).

#### TSV

10 columns total, printing the first 6 by default (`target_type`, `target`, `directory`, `status`, `expected_checksum`, `actual_checksum`), with optional `missing`, `unexpected`, `changed`, and `error`:

```text
target_type	target	directory	status	expected_checksum	actual_checksum
backup	./backups/before-update	./mods	mismatch	bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222	aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
```

| Column | Default | Description |
| --- | --- | --- |
| `target_type` | Yes | `backup` or `checksum` |
| `target` | Yes | Backup directory path or expected checksum |
| `directory` | Yes | Compared directory path |
| `status` | Yes | `match`, `mismatch`, or `failed` |
| `expected_checksum` | Yes | Expected checksum; empty string on failure |
| `actual_checksum` | Yes | Actual directory checksum; empty string if directory hashing failed |
| `missing` | No | Missing file count (non-negative integer for successful `backup` comparisons) |
| `unexpected` | No | Extra file count (non-negative integer for successful `backup` comparisons) |
| `changed` | No | Modified file count (non-negative integer for successful `backup` comparisons) |
| `error` | No | Single-line error chain on failure; empty string otherwise |

#### JSON

Schema (`FileRecord` is defined in [`verify`](#json-2), `ErrorObject` in [`mods cache`](cache.md#json)):

```ts
type BackupVerifyWithOutput = BackupVerifyWithItem[];

type BackupVerifyWithItem = {
  target_type: "backup" | "checksum";
  target: string;
  directory: string;
  status: "match" | "mismatch" | "failed";
  expected_checksum: string | null;
  actual_checksum: string | null;
  differences:
    | {
        kind: "missing" | "unexpected" | "changed";
        path: string;
        expected: FileRecord | null;
        actual: FileRecord | null;
      }[]
    | null;
  error: ErrorObject | null;
};
```

Example:

```json
[
  {
    "target_type": "backup",
    "target": "./backups/before-update",
    "directory": "./mods",
    "status": "mismatch",
    "expected_checksum": "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
    "actual_checksum": "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
    "differences": [
      {
        "kind": "missing",
        "path": "old.jar",
        "expected": {
          "path": "old.jar",
          "blake3": "cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333",
          "size": 4096
        },
        "actual": null
      }
    ],
    "error": null
  }
]
```

### Notes

- **Exit codes**: Returns `0` when all targets match; prints the complete report and exits with code `1` on any `mismatch` or `failed` entry; exits with code `2` if no comparison target is provided or non-empty stdin lacks `--input`.

---

## `mcpm-tools mods backup delete`

Safely delete one or more read-only backup directories (`manifest.mcbackup` and `data/`) while preserving write protection on the content cache and other hard-linked copies.

```text
mcpm-tools mods backup delete [OPTIONS] [BACKUP]...
```

### Options

| Option | Description |
| --- | --- |
| `[BACKUP]...` | Backup directories to delete; redirected stdin appends one literal path per non-empty line (deduplicated preserving first occurrence); at least one is required |

See [README](../README.md) for global options.

### Examples

```sh
# Delete multiple old backup directories
mcpm-tools mods backup delete ./backups/old-1 ./backups/old-2

# Pass backup directories to delete via stdin
printf '%s\n' './backups/old-1' | mcpm-tools mods backup delete

# Output JSON deletion results
mcpm-tools mods backup delete ./backups/old-1 --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-backup deletion success or failure status |
| `json` | `--json` / `--format json` | JSON array in deduplicated input order |

### Output format

#### Console

```text
Backup: ./backups/old-1
  The backup was deleted successfully.
```

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](cache.md#json)):

```ts
type BackupDeleteOutput = {
  backup: string;
  status: "deleted" | "failed";
  error: ErrorObject | null;
}[];
```

Example:

```json
[
  {
    "backup": "./backups/old-1",
    "status": "deleted",
    "error": null
  }
]
```

### Notes

- **Safe deletion scope**: Validates manifest format before deleting, accepting only backup directories containing `manifest.mcbackup` and optional `data/` (including incomplete or corrupted `data/` so damaged backups can be cleaned up), and adjusts deletion protection only on the backup directory itself without altering shared objects or cache permissions. If any directory fails to delete, the full report is emitted and the command exits with code `1`.
