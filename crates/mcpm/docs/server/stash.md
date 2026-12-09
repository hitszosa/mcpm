# Mod snapshots (`mcpm stash`)

Save, compare, verify, and switch complete snapshots of a Minecraft server's `mods/` directory. Each snapshot records a name, UUID, creation timestamp, and content digests of every regular file under `mods/`.

```text
mcpm stash [OPTIONS] <COMMAND>
```

[简体中文](../../docs-zh/server/stash.md)

## Common arguments and rules

### Target server

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Target server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` (accepted before or after the subcommand) |

See [Overview](../README.md) for global options.

### Snapshot scope and storage

- Snapshots include every regular file under `mods/` (including disabled mods and non-JAR files) and omit empty directories. Worlds, configuration files, startup scripts, and server identity metadata are outside snapshot scope.
- Snapshot indexes, HEAD, and the server's local content store live under `.mcpm/stash/`, while backup manifests live under `.mcpm/data/<backup UUID>/`. Keep `.mcpm/stash/` and `.mcpm/data/` together when migrating or backing up a server.
- Verification and switching use the server's local stash storage. See [Mod file backup](../mods/backup.md) for backup format and integrity verification, and [stash cache protection](../legacy/cache.md) for cache protection rules.

### HEAD and workspace state

**HEAD** records the most recently saved or switched-to snapshot and serves as the baseline for `status` and `switch`:

| State | Meaning | `switch` requires `--force` |
| --- | --- | --- |
| `clean` | `mods/` matches HEAD | No |
| `modified` | `mods/` has additions, removals, or edits relative to HEAD | Yes |
| `untracked` | No HEAD exists yet | Yes |

### Snapshot selection and naming

- Names are unique, case-sensitive, support spaces and Unicode, and must contain visible characters.
- Single-target commands (`switch`, `rename`) take either `--name <NAME>` or `--id <UUID>`.
- Multi-target commands (`info`, `delete`, `verify`) combine the following selectors:

| Option | Description |
| --- | --- |
| `--name <NAME>` | Exact name; repeatable (commas inside names are treated literally) |
| `--names <NAME,NAME>` | Comma-separated list of names |
| `--id <UUID>` | Full UUID; repeatable |
| `--ids <UUID,UUID>` | Comma-separated list of UUIDs |
| `--input <name\|id>` | Parse each non-empty line from standard input as a name or UUID |

Multi-target commands process inputs in the order `--name`, `--names`, `--id`, `--ids`, then stdin, deduplicating repeated references to the same snapshot automatically.

---

## `mcpm stash create`

Save the current `mods/` directory as a new snapshot and point HEAD to it.

```text
mcpm stash create [OPTIONS] <NAME>
```

### Options

| Option | Description |
| --- | --- |
| `<NAME>` | Unique, case-sensitive snapshot name |
| `--parallelism <N>` | Maximum number of files processed concurrently per stage (positive integer; defaults to host runtime configuration) |

### Examples

```sh
# Save the current mods/ directory as a snapshot
mcpm stash create "stable"

# Limit concurrency and target a specific server directory
mcpm stash -s ./server create "experimental" --parallelism 4

# Create a snapshot and output JSON
mcpm stash create "stable" --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints the snapshot name, status, and UUID in a terminal; includes creation time and backup UUID when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
create: stable  created
  11111111-1111-4111-8111-111111111111
```

When redirected (non-terminal):

```text
create: stable  created
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

Schema definition:

```ts
type StashSnapshot = {
  id: string;
  name: string;
  created_at: string; // RFC 3339 UTC
  backup_id: string;
};
```

Example:

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "stable",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222"
}
```

### Notes

- **Change requirement**: Returns an error if `mods/` is identical to the current HEAD; creation succeeds directly when no HEAD exists yet.
- **Concurrency**: Keep `mods/` unchanged while creating a snapshot; concurrent stash write commands on the same server return an error immediately.

---

## `mcpm stash switch`

Verify the target snapshot's integrity, restore `mods/` to that snapshot's contents, and update HEAD to the target snapshot.

```text
mcpm stash switch [OPTIONS] <--name <NAME>|--id <UUID>>
```

### Options

| Option | Description |
| --- | --- |
| `--name <NAME>` | Exact name of the target snapshot; mutually exclusive with `--id` |
| `--id <UUID>` | Full UUID of the target snapshot; mutually exclusive with `--name` |
| `--force` | Allow discarding current `mods/` changes when in `modified` or `untracked` state |
| `--parallelism <N>` | Maximum number of files processed concurrently per stage (positive integer; defaults to host runtime configuration) |

### Examples

```sh
# Switch to a snapshot by name
mcpm stash switch --name stable

# Switch by UUID
mcpm stash switch --id 11111111-1111-4111-8111-111111111111

# Discard unsaved changes, force switch, and output JSON
mcpm stash switch --name stable --force --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints the snapshot name, `switched` or `unchanged` status, and identifiers |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
switch: stable  switched
  11111111-1111-4111-8111-111111111111
```

When redirected (non-terminal):

```text
switch: stable  switched
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

Schema definition (see [`create`](#json) for `StashSnapshot`):

```ts
type StashSwitchOutput = StashSnapshot & {
  changed: boolean; // false when the target is already a clean HEAD
};
```

Example:

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "stable",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222",
  "changed": true
}
```

### Notes

- **Verify before replace**: Verifies the target snapshot manifest and local backup files before switching (including with `--force` or when targeting HEAD). Switching replaces `mods/` completely and removes files outside the snapshot; HEAD updates after replacement finishes.
- **Interrupted switch**: If switching is interrupted, run [`mcpm stash status`](#mcpm-stash-status) first to check the current workspace state.

---

## `mcpm stash status`

Compare the current `mods/` directory against HEAD and list added, removed, and modified files.

```text
mcpm stash status [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--parallelism <N>` | Maximum number of files processed concurrently per stage (positive integer; defaults to host runtime configuration) |

### Examples

```sh
# Check current mods/ state relative to HEAD
mcpm stash status

# Check a specific server and output JSON
mcpm stash -s ./server status --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays workspace state, HEAD details, overall checksums, and per-file differences |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
Status: modified
HEAD: stable
  11111111-1111-4111-8111-111111111111
Expected checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
Actual checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
Added: lithium.jar
  Actual size: 53.0 KiB (54321 B)
  Actual BLAKE3: cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333
```

When redirected (non-terminal):

```text
Status: modified
HEAD: stable
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
Expected checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
Actual checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
Differences (1):
  added: lithium.jar
    Actual: 54321 bytes, blake3=cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333
```

#### JSON

Schema definition (see [`create`](#json) for `StashSnapshot`):

```ts
type StashStatusOutput = {
  state: "clean" | "modified" | "untracked";
  head: StashSnapshot | null; // null when untracked
  expected_checksum: string | null;
  actual_checksum: string | null;
  differences: {
    change: "added" | "removed" | "modified";
    path: string;
    expected: FileDigest | null;
    actual: FileDigest | null;
  }[];
};

type FileDigest = {
  size: number;
  blake3: string;
};
```

Example:

```json
{
  "state": "modified",
  "head": {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "stable",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222"
  },
  "expected_checksum": "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
  "actual_checksum": "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
  "differences": [
    {
      "change": "added",
      "path": "lithium.jar",
      "expected": null,
      "actual": {
        "size": 54321,
        "blake3": "cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333"
      }
    }
  ]
}
```

### Notes

- **Exit code**: `clean`, `modified`, and `untracked` are normal inspection outcomes and return exit code `0`.

---

## `mcpm stash list`

List saved snapshot index entries sorted from newest to oldest creation time (breaking ties by ascending UUID).

```text
mcpm stash list [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-H`, `--headers` | Print column headers on the first line in **TSV** mode |
| `-C <NITHB>` | Select columns by single letter: `N`=`name`, `I`=`id`, `T`=`time`, `H`=`head`, `B`=`backup` |
| `--columns <COLS>` | Select output columns (comma-separated); combinable with `-C` and `--column` |
| `--column <COL>` | Select a single output column; repeatable |
| `--details` | Display all 5 lightweight fields when no explicit columns are selected |

### Examples

```sh
# List all snapshots
mcpm stash list

# Output all 5 columns as TSV with headers
mcpm stash list --details --tsv -H

# Output only name and UUID columns
mcpm stash list -C NI

# Output a JSON array
mcpm stash list --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Prints name, creation time, and `HEAD` marker per line by default; displays labeled fields with `--details` or explicit column selection |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Outputs 3 columns (`name`, `time`, `head`) by default, or all 5 columns with `--details` |
| `json` | `--json` / `--format json` | Outputs a JSON array (`[]` when empty) |

### Output format

#### Console

Default compact list:

```text
experimental  2026-12-08T09:30:00Z  HEAD
stable  2026-12-08T08:00:00Z
```

#### TSV

All 5 columns with `--details --tsv -H`:

```text
name	id	time	head	backup
experimental	33333333-3333-4333-8333-333333333333	2026-12-08T09:30:00Z	true	44444444-4444-4444-8444-444444444444
stable	11111111-1111-4111-8111-111111111111	2026-12-08T08:00:00Z	false	22222222-2222-4222-8222-222222222222
```

| Letter | Column | Description |
| --- | --- | --- |
| `N` | `name` | Snapshot name |
| `I` | `id` | Snapshot UUID |
| `T` | `time` | Creation timestamp (RFC 3339 UTC) |
| `H` | `head` | Whether this snapshot is HEAD (`true` / `false`; empty if HEAD is unreadable) |
| `B` | `backup` | Associated backup UUID |

#### JSON

Schema definition (see [`create`](#json) for `StashSnapshot`):

```ts
type StashListOutput = (StashSnapshot & {
  head: boolean | null; // null if HEAD is unreadable
  backup_path: string;
})[];
```

Example:

```json
[
  {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "stable",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "head": true,
    "backup_path": "/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222"
  }
]
```

### Notes

- **Lightweight read**: Reads snapshot index metadata only, without hashing `mods/` or reading backup manifests.
- **Large lists and partial corruption**: Terminal Console prompts for confirmation before expanding more than 80 entries. If HEAD or individual index entries are corrupted, readable entries are still printed to `stdout` while diagnostics are written to `stderr` with exit code `1`.

---

## `mcpm stash info`

Read index and backup manifest metadata for selected snapshots, with optional per-file listing.

```text
mcpm stash info [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--name`, `--names`, `--id`, `--ids`, `--input` | Select one or more snapshots; see [Snapshot selection and naming](#snapshot-selection-and-naming) |
| `-H`, `--headers` | Print column headers on the first line in **TSV** mode |
| `-C <NITHBPCFS>` | Select columns by single letter (extends `list` with `P`=`path`, `C`=`checksum`, `F`=`files`, `S`=`size`) |
| `--columns <COLS>` / `--column <COL>` | Select output columns by name, replacing the default 9 columns |
| `--details` | Append per-file entries in Console output and populate the `files` array in JSON |

### Examples

```sh
# Inspect a single snapshot summary
mcpm stash info --name stable

# Inspect full details including per-file manifest entries
mcpm stash info --name stable --details

# Inspect multiple snapshots as TSV with headers
mcpm stash info --names stable,experimental --tsv -H

# Query multiple snapshots by name from stdin and output JSON
printf '%s\n' stable experimental | mcpm stash info --input name --details --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Prints labeled fields, appending per-file entries with `--details` |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Outputs all 9 columns by default; supports `-H` and column selection |
| `json` | `--json` / `--format json` | Outputs a JSON array, populating `files` when `--details` is passed |

### Output format

#### Console

```text
name: stable
id: 11111111-1111-4111-8111-111111111111
time: 2026-12-08T08:00:00Z
head: true
backup: 22222222-2222-4222-8222-222222222222
path: /srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222
checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
files: 1
size: 120.6 KiB (123456 B)
  File: sodium.jar
    BLAKE3: abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123
    Size: 120.6 KiB (123456 B)
```

#### TSV

Outputs all 9 columns by default (`size` is an exact byte integer):

```text
name	id	time	head	backup	path	checksum	files	size
stable	11111111-1111-4111-8111-111111111111	2026-12-08T08:00:00Z	true	22222222-2222-4222-8222-222222222222	/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef	1	123456
```

| Letter | Column | Description |
| --- | --- | --- |
| `N` | `name` | Snapshot name |
| `I` | `id` | Snapshot UUID |
| `T` | `time` | Creation timestamp (RFC 3339 UTC) |
| `H` | `head` | Whether this snapshot is HEAD (`true` / `false`; empty if unreadable) |
| `B` | `backup` | Associated backup UUID |
| `P` | `path` | Backup directory path |
| `C` | `checksum` | Overall snapshot checksum |
| `F` | `files` | Manifest file count |
| `S` | `size` | Total file content size in bytes (excluding the manifest) |

#### JSON

Schema definition (see [`create`](#json) for `StashSnapshot`):

```ts
type StashInfoOutput = (StashSnapshot & {
  head: boolean | null;
  backup_path: string;
  checksum: string | null;
  file_count: number | null;
  size: number | null;
  files:
    | {
        path: string;
        size: number;
        blake3: string;
      }[]
    | null; // populated only when --details is passed
})[];
```

Example:

```json
[
  {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "stable",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "head": true,
    "backup_path": "/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222",
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "file_count": 1,
    "size": 123456,
    "files": [
      {
        "path": "sodium.jar",
        "size": 123456,
        "blake3": "abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123"
      }
    ]
  }
]
```

### Notes

- **Read-only inspection**: Reads index and manifest metadata without verifying stored file contents; run [`mcpm stash verify`](#mcpm-stash-verify) for full integrity verification.
- **Partial failures**: If some targets fail to resolve or read, remaining successful entries are printed to `stdout` while diagnostics go to `stderr` with exit code `1`.

---

## `mcpm stash rename`

Change the name of a snapshot while preserving its UUID, creation time, backup content, and HEAD status.

```text
mcpm stash rename [OPTIONS] <--name <NAME>|--id <UUID>> <NEW_NAME>
```

### Options

| Option | Description |
| --- | --- |
| `--name <NAME>` | Current exact name of the snapshot; mutually exclusive with `--id` |
| `--id <UUID>` | Full UUID of the snapshot; mutually exclusive with `--name` |
| `<NEW_NAME>` | New unique snapshot name |

### Examples

```sh
# Rename a snapshot by name
mcpm stash rename --name stable "stable-lts"

# Rename by UUID and output JSON
mcpm stash rename --id 11111111-1111-4111-8111-111111111111 "stable-lts" --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints the updated snapshot name, `renamed` status, and identifiers |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal:

```text
rename: stable-lts  renamed
  11111111-1111-4111-8111-111111111111
```

When redirected (non-terminal):

```text
rename: stable-lts  renamed
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

Uses the same `StashSnapshot` schema as [`create`](#json):

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "stable-lts",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222"
}
```

### Notes

- **Idempotent rename**: Passing the snapshot's existing name succeeds directly without writing to disk.

---

## `mcpm stash delete`

Delete selected snapshots while keeping the `mods/` directory and local content store intact (files shared with other snapshots remain available).

```text
mcpm stash delete [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--name`, `--names`, `--id`, `--ids`, `--input` | Select one or more snapshots to delete; see [Snapshot selection and naming](#snapshot-selection-and-naming) |

### Examples

```sh
# Delete a single snapshot
mcpm stash delete --name experimental

# Batch-delete by UUID and output JSON
mcpm stash delete --ids 11111111-1111-4111-8111-111111111111,33333333-3333-4333-8333-333333333333 --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints per-item deletion results and failure diagnostics followed by a summary line |
| `json` | `--json` / `--format json` | Outputs a JSON array of per-item results |

### Output format

#### Console

In a terminal:

```text
delete: experimental  deleted
  33333333-3333-4333-8333-333333333333
Summary: total=1 deleted=1 failed=0
```

When redirected (non-terminal):

```text
delete: experimental  deleted
  ID: 33333333-3333-4333-8333-333333333333
  Backup: 44444444-4444-4444-8444-444444444444
Summary: total=1 deleted=1 failed=0
```

#### JSON

Schema definition (see [`mcpm new`](new.md#json) for `ErrorDetail`):

```ts
type StashDeleteOutput = {
  target: string;
  target_type: "name" | "id";
  status: "deleted" | "failed";
  id: string | null;
  name: string | null;
  created_at: string | null;
  backup_id: string | null;
  error: ErrorDetail | null;
}[];
```

Example:

```json
[
  {
    "target": "experimental",
    "target_type": "name",
    "status": "deleted",
    "id": "33333333-3333-4333-8333-333333333333",
    "name": "experimental",
    "created_at": "2026-12-08T09:30:00Z",
    "backup_id": "44444444-4444-4444-8444-444444444444",
    "error": null
  }
]
```

### Notes

- **HEAD protection**: Deletion runs directly without an extra prompt. If the selection includes the current HEAD or if HEAD is unreadable, preflight aborts the entire batch and exits with code `1`.
- **Partial batch failures**: Remaining targets are deleted one by one so an individual failure allows subsequent items to proceed; if any item fails, the full report is printed and the command exits with code `1`.

---

## `mcpm stash verify`

Verify backup format, file manifests, file sizes, and BLAKE3 checksums for selected snapshots, while also checking HEAD readability.

```text
mcpm stash verify [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--name`, `--names`, `--id`, `--ids`, `--input` | Select one or more snapshots; see [Snapshot selection and naming](#snapshot-selection-and-naming) |
| `--parallelism <N>` | Maximum number of files processed concurrently per stage (positive integer; defaults to host runtime configuration) |

### Examples

```sh
# Verify a single snapshot
mcpm stash verify --name stable

# Verify multiple snapshots concurrently
mcpm stash verify --ids 11111111-1111-4111-8111-111111111111,33333333-3333-4333-8333-333333333333 --parallelism 4

# Output verification results as JSON
mcpm stash verify --name stable --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints per-item verification results and failure evidence followed by a summary line |
| `json` | `--json` / `--format json` | Outputs a JSON array of per-item verification results |

### Output format

#### Console

In a terminal:

```text
verify: stable  valid
  11111111-1111-4111-8111-111111111111
Summary: total=1 passed=1 failed=0 head=ok
```

When redirected (non-terminal), prints `HEAD:` status explicitly at the top:

```text
HEAD: ok
verify: stable  valid
  ID: 11111111-1111-4111-8111-111111111111
  Backup: 22222222-2222-4222-8222-222222222222
Summary: total=1 passed=1 failed=0 head=ok
```

#### JSON

Schema definition (see [`mcpm new`](new.md#json) for `ErrorDetail`; if HEAD is corrupted, the first item appears with `target: "HEAD"`, `target_type: "head"`, and `status: "failed"`):

```ts
type StashVerifyOutput = {
  target: string;
  target_type: "name" | "id" | "head";
  status: "valid" | "failed";
  id: string | null;
  name: string | null;
  created_at: string | null;
  backup_id: string | null;
  error: ErrorDetail | null;
}[];
```

Example:

```json
[
  {
    "target": "stable",
    "target_type": "name",
    "status": "valid",
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "stable",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "error": null
  },
  {
    "target": "corrupted",
    "target_type": "name",
    "status": "failed",
    "id": null,
    "name": null,
    "created_at": null,
    "backup_id": null,
    "error": {
      "remote": false,
      "message": "backup file BLAKE3 verification failed",
      "causes": ["a required backup file is missing"],
      "branches": [],
      "tips": []
    }
  }
]
```

### Notes

- **Read-only batch execution**: Verification inspects saved snapshots and local backup files without comparing against `mods/` or modifying files. Individual failures or a corrupted HEAD allow remaining targets to be checked, printing the full report and exiting with code `1`.
