# Mod file backups (`mcpm-tools mods backup`)

Create, verify, compare, checksum, apply, and delete verified read-only directory backups. Backups recursively include every regular file (including `.jar.disabled` and non-JAR files), omit empty directories, and never unpack archives. All subcommands support `--ssh` to run directly on a remote host.

[简体中文](../../docs-zh/mods/backup.md)

## Command form

```text
mcpm-tools mods backup <create|apply|verify|checksum|verify-with|delete> [OPTIONS] ...
```

## `mcpm-tools mods backup create`

Create a verified, read-only directory backup.

```text
mcpm-tools mods backup create [OPTIONS] <SOURCE> <BACKUP>
```

### Options

| Option | Description |
| --- | --- |
| `<SOURCE>` | Existing source directory to back up recursively. |
| `<BACKUP>` | New or empty backup directory; its parent must exist. |
| `--mode <MODE>` | Cache-to-backup transfer mode: `hard-link` (default), `copy`, or `prefer-hard-link`; conflicts with `--cache-only`. |
| `--cache-only` | Publish only `manifest.mcbackup` without `data/`; restoration depends on the referenced cache contents. |
| `--cache-dir <PATH>` | Initialized content cache directory; defaults to `~/.mcpm/cache/mods`. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files per stage (default: `10`). |
| `--details` | Include per-file paths, BLAKE3 hashes, sizes, and transfer methods in Console output. |
| `-H`, `--headers` | Print the header row in Raw TSV output; ignored by Console. |

### Examples

```sh
mcpm-tools mods backup create ./mods ./backups/before-update
mcpm-tools mods backup create ./mods ./backups/portable --mode copy -p 4
mcpm-tools mods backup create ./mods ./backups/manifest-only --cache-only
```

### Behavior

- Source files are copied into the cache and fully verified before publishing, leaving independent source files writable.
- Source, backup, and cache directories must not overlap; symbolic links, special files, and invalid paths are rejected.
- `--cache-only` fully verifies all referenced cache contents and prints cache-dependency notices to stderr (including in Raw mode).
- Raw mode emits one 9-column TSV row on success: `operation`, `destination`, `files`, `size`, `actual_size`, `shared_size`, `checksum`, `copied`, `hard_linked`.

---

## `mcpm-tools mods backup apply`

Verify a backup and restore its files to a target directory, lazily falling back to a content cache for any missing `data/` files.

```text
mcpm-tools mods backup apply [OPTIONS] <BACKUP> <TARGET>
```

### Options

| Option | Description |
| --- | --- |
| `<BACKUP>` | Backup directory containing `manifest.mcbackup`. |
| `<TARGET>` | Destination directory (must be absent or empty unless `-f` / `--force` is passed; parent must exist). |
| `--cache-dir <PATH>` | Existing fallback cache for missing files; defaults to `~/.mcpm/cache/mods`. Complete backups never open a cache. |
| `--mode <MODE>` | Transfer mode into `<TARGET>`: `copy` (default, writable files), `hard-link`, or `prefer-hard-link`. |
| `-f`, `--force` | Replace a non-empty target directory after verification succeeds, removing extra files; never skips verification. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files per stage (default: `10`). |
| `--details` | Show per-file sources and transfer methods in Console output. |
| `-H`, `--headers` | Print the header row in Raw TSV output. |

### Examples

```sh
mcpm-tools mods backup apply ./backups/before-update ./mods
mcpm-tools mods backup apply ./backups/before-update ./mods -f
mcpm-tools mods backup apply ./backups/manifest-only ./mods --cache-dir ./cache
```

### Behavior

- Cache fallback triggers only for **missing** backup data files; corrupt, unreadable, invalid-type, or unexpected extra files fail immediately.
- Files are staged and verified in a sibling directory before replacing `<TARGET>`, with rollback attempted on publication failure.
- Raw mode emits the same 9-column TSV as `create` with `operation` set to `apply`.

---

## `mcpm-tools mods backup verify`

Verify self-contained integrity of one or more backups without applying them or opening a cache.

```text
mcpm-tools mods backup verify [OPTIONS] [BACKUP]...
```

### Options

| Option | Description |
| --- | --- |
| `[BACKUP]...` | Backup directories; redirected stdin appends one literal directory per nonblank line (deduplicated in first-seen order). At least one path is required. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files verified within each backup (default: `10`). |
| `--details` | Include per-file verification records in Console output. |
| `-H`, `--headers` | Print the header row in Raw TSV output. |

### Examples

```sh
mcpm-tools mods backup verify ./backups/a ./backups/b -p 4
printf '%s\n' './backups/a' './backups/b' | mcpm-tools mods backup verify --raw -H
```

### Behavior

- Checks manifest format, checksum, complete `data/` file set, sizes, and full BLAKE3 hashes; non-empty `--cache-only` backups report `invalid`.
- Continues after individual failures and exits non-zero if any backup fails.
- Raw mode emits one 5-column TSV row per backup: `backup`, `status` (`valid` / `invalid`), `files`, `size`, `checksum` (last three columns blank on failure).

---

## `mcpm-tools mods backup checksum`

Compute backup-compatible checksums for one or more directories without creating backups or touching any cache.

```text
mcpm-tools mods backup checksum [OPTIONS] [DIRECTORY]...
```

### Options

| Option | Description |
| --- | --- |
| `[DIRECTORY]...` | Directories to hash; redirected stdin appends one literal directory per nonblank line (deduplicated in first-seen order). At least one directory is required. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files hashed within each directory (default: `10`). |
| `--details` | Include per-file records in Console output. |
| `-H`, `--headers` | Print the `directory	checksum` header row in Raw TSV output. |

### Examples

```sh
mcpm-tools mods backup checksum ./mods ./another-mods
printf '%s\n' './mods' './another-mods' | mcpm-tools mods backup checksum --raw -H
```

### Behavior

- Computes an independent 64-character lowercase hex BLAKE3 semantic checksum per directory; relative paths are normalized to `/`, empty directories are omitted, and symbolic links or special files are rejected.
- Directories run sequentially and continue after failures; any failure exits non-zero with diagnostics on stderr.
- **Raw mode**: Emits one 2-column TSV row per directory: `directory` and `checksum`. Failed directories emit `<directory>\t` (empty checksum column) so multi-directory batches stay row-aligned.

---

## `mcpm-tools mods backup verify-with`

Hash a directory once and compare it against one or more backup manifests or expected checksums.

```text
mcpm-tools mods backup verify-with [OPTIONS] <MODS_DIR>
```

### Options

| Option | Description |
| --- | --- |
| `<MODS_DIR>` | Directory whose files are compared. |
| `--backup <BACKUP>` / `--backups <BACKUPS>` | Backup directories to compare against (repeatable or comma-separated; validates manifest only, without reading `data/`). |
| `--checksum <CHECKSUM>` / `--checksums <CHECKSUMS>` | Expected 64-character lowercase hex checksums (repeatable or comma-separated). |
| `--input <TYPE>` | Interpret nonblank stdin lines as `backup` or `checksum`; required when stdin is non-empty. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files hashed in `<MODS_DIR>` (default: `10`). |
| `--details` | List computed directory files in Console output. |
| `-H`, `--headers` | Print the header row in Raw TSV output. |

### Examples

```sh
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update
mcpm-tools mods backup verify-with ./mods --checksum <64-hex-checksum>
mcpm-tools mods backup checksum ./mods --raw | cut -f2 | mcpm-tools mods backup verify-with ./another-mods --input checksum
```

### Behavior

- For manifest mismatches, Console lists missing, unexpected, and changed files (size or BLAKE3 differences).
- Exits `0` only when all targets match; any mismatch or failure exits non-zero.
- Raw mode emits 6-column TSV: `target_type`, `target`, `directory`, `status` (`match` / `mismatch` / `failed`), `expected_checksum`, `actual_checksum`.

---

## `mcpm-tools mods backup delete`

Safely delete one or more read-only backup directories (`manifest.mcbackup` and `data/`) while preserving cached content and other hard links' write protection.

```text
mcpm-tools mods backup delete [OPTIONS] [BACKUP]...
```

### Options

| Option | Description |
| --- | --- |
| `[BACKUP]...` | Backup directories to delete; redirected stdin appends one literal directory per nonblank line (deduplicated in first-seen order). At least one path is required. |
| `-H`, `--headers` | Print the `backup	status` header row in Raw TSV output. |

### Examples

```sh
mcpm-tools mods backup delete ./backups/old-1 ./backups/old-2
printf '%s\n' './backups/old-1' | mcpm-tools mods backup delete --raw -H
```

### Behavior

- Validates manifest integrity and rejects unrelated top-level entries before deleting; allows missing or corrupt `data/` so partial backups can be cleaned up.
- Temporarily relaxes directory permissions only, never modifying shared file or cache permissions; unlinks symbolic links inside `data/` without following targets.
- Raw mode emits one 2-column TSV row per backup: `backup` and `status` (`deleted` or `failed`).
