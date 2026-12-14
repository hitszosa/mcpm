# Enable, disable, and remove mods (`enable`, `disable`, `remove`)

Enable, disable, or safely delete outer mod archives in a directory while checking for newly introduced dependency breaks and conflicts before modifying disk state. For registered servers using server loader and runtime metadata, see [`mcpm mods` lifecycle commands](../server/mods/lifecycle.md).

[简体中文](../../docs-zh/mods/lifecycle.md)

---

## `mcpm-tools mods enable`

Rename disabled `.jar.disabled` files to `.jar` so they become active, checking beforehand whether the change introduces missing required dependencies, incompatible versions, conflicts, or duplicate top-level mod IDs.

```text
mcpm-tools mods enable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by file path, exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the target directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-d`, `--directory <PATH>` | Target mod directory; defaults to `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification and dependency checks (`forge`, `neoforge`, `fabric`) |
| `-f`, `--force` | Proceed despite detected dependency impacts and allow replacing an existing regular file at the target path |
| `-n`, `--dry-run` | Preview state changes and detected dependency impacts without modifying files on disk |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache behavior; mutually exclusive |

See [README](../README.md) for global options.

### Examples

```sh
# Enable a specific mod
mcpm-tools mods enable sodium -d ./mods

# Preview enabling and dependency impacts with dry-run
mcpm-tools mods enable --file sodium-fabric.jar.disabled -d ./mods -n

# Force-enable all disabled mods in a directory
mcpm-tools mods enable -a -d ./mods -f

# Output a JSON report
mcpm-tools mods enable sodium -d ./mods -n --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file status lines and summary; prompts for confirmation on an interactive terminal when dependency impacts are detected |
| `json` | `--json` / `--format json` | Single JSON object covering applied, dry-run, and blocked outcomes |

### Output format

#### Console

```text
Enabled sodium.jar.disabled -> sodium.jar
Already enabled fabric-api.jar

Enabled 1 mod(s). (1 already enabled)
```

With `-n` / `--dry-run`, actions appear as `Would enable` and `Dry run: would enable ...`. When newly introduced dependency impacts are found, an interactive terminal lists the affected items on `stderr` and prompts for confirmation; non-interactive execution prints the details and `-f` guidance to `stderr` and exits with code `1`.

#### JSON

Schema (`Problem` is defined in [`mods check`](check.md#json)):

```ts
type SetEnabledOutput = {
  action: "enable" | "disable";
  outcome: "applied" | "dry_run" | "blocked" | "nested_only_matches";
  directory: string | null;
  dry_run: boolean;
  blocked: boolean;
  items: {
    source_path: string;
    target_path: string;
    source_filename: string;
    target_filename: string;
    status: "enabled" | "disabled" | "already_enabled" | "already_disabled";
    overwrote_existing: boolean;
  }[];
  impacts: Problem[];
  ignored_impacts: Problem[];
  nested_only_matches: NestedOnlyMatch[];
};

type NestedOnlyMatch = {
  query: string;
  matches: {
    outer_filename: string;
    nested_source: string[];
  }[];
};
```

Example:

```json
{
  "action": "enable",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/mc/mods/sodium.jar.disabled",
      "target_path": "/srv/mc/mods/sodium.jar",
      "source_filename": "sodium.jar.disabled",
      "target_filename": "sodium.jar",
      "status": "enabled",
      "overwrote_existing": false
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### Notes

- **Idempotent state**: Targets already named `.jar` succeed with status `already_enabled`.
- **Incremental dependency checks**: Only missing dependencies, incompatible versions, conflicts, and duplicate top-level declarations newly introduced by enabling are flagged; pre-existing issues in the directory do not block the operation.
- **Target replacement and nested protection**: Replacing an existing `.jar` requires explicit `-f` / `--force` (confirming a dependency prompt interactively does not enable overwriting). If a query matches only a nested mod inside an outer JAR, specify the host archive explicitly with `--file <OUTER_JAR>`. Symbolic links, directories, and paths outside the target directory are rejected.
- **Exit codes**: `applied` and `dry_run` return `0`; `blocked` and `nested_only_matches` emit full output and exit with code `1`.

---

## `mcpm-tools mods disable`

Rename enabled `.jar` files to `.jar.disabled` so they are inactive, checking beforehand whether remaining enabled mods would lose a required dependency.

```text
mcpm-tools mods disable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Target mod selectors; at least one is required |
| `-d`, `--directory <PATH>` | Target mod directory; defaults to `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification and dependency checks |
| `-f`, `--force` | Proceed despite detected dependency impacts and allow replacing an existing regular `.jar.disabled` file |
| `-n`, `--dry-run` | Preview state changes and detected dependency impacts without modifying files on disk |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache behavior; mutually exclusive |

See [README](../README.md) for global options.

### Examples

```sh
# Disable a specific mod
mcpm-tools mods disable sodium -d ./mods

# Preview disabling impact with dry-run
mcpm-tools mods disable --modid iris -d ./mods -n

# Force-disable multiple mods by mod ID via stdin
printf '%s\n' sodium iris | mcpm-tools mods disable -d ./mods --input modid -f

# Output a JSON report
mcpm-tools mods disable sodium -d ./mods --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file status lines and summary; prompts for confirmation on an interactive terminal when dependency impacts are detected |
| `json` | `--json` / `--format json` | Single `SetEnabledOutput` JSON object |

### Output format

#### Console

```text
Disabled sodium.jar -> sodium.jar.disabled

Disabled 1 mod(s). (0 already disabled)
```

#### JSON

Uses the same `SetEnabledOutput` schema as [`enable`](#json) with `action` set to `"disable"`:

```ts
type DisableOutput = SetEnabledOutput;
```

```json
{
  "action": "disable",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/mc/mods/sodium.jar",
      "target_path": "/srv/mc/mods/sodium.jar.disabled",
      "source_filename": "sodium.jar",
      "target_filename": "sodium.jar.disabled",
      "status": "disabled",
      "overwrote_existing": false
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### Notes

- **Idempotent state**: Targets already named `.jar.disabled` succeed with status `already_disabled`.
- **Incremental dependency checks**: Checks only whether remaining enabled mods lose a required dependency due to this operation. File boundary and nested protection rules match [`enable`](#mcpm-tools-mods-enable).

---

## `mcpm-tools mods remove`

Safely delete regular outer mod files (`.jar` and `.jar.disabled`, alias `rm`) directly inside the target directory without modifying any mod cache entries.

```text
mcpm-tools mods remove [OPTIONS] [INPUT]...
mcpm-tools mods rm [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Target mod selectors; at least one is required |
| `-d`, `--directory <PATH>` | Target mod directory; defaults to `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification and dependency checks |
| `-y`, `--yes` | Confirm full-directory deletion with `-a` / `--all` (required in non-interactive or JSON mode) |
| `-f`, `--force` | Proceed despite detected dependency impacts and also confirm `-a` / `--all` |
| `-n`, `--dry-run` | Preview files to delete and dependency impacts without deleting anything |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache behavior; mutually exclusive |

See [README](../README.md) for global options.

### Examples

```sh
# Safely remove a specific mod
mcpm-tools mods remove sodium -d ./mods

# Preview deletion and dependency impact with dry-run
mcpm-tools mods rm --file fabric-api.jar -d ./mods -n

# Confirm deleting all mod files in a directory
mcpm-tools mods remove -a -d ./mods -y

# Preview removal in JSON format
mcpm-tools mods rm sodium -d ./mods -n --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file removal status, size, enabled state, and total size summary |
| `json` | `--json` / `--format json` | Single JSON object including `requires_confirm_all` and impact details |

### Output format

#### Console

```text
Removed sodium.jar (512.00KiB (524288 bytes), enabled)

Removed 1 mod file(s). (512.00KiB (524288 bytes))
```

With `-n` / `--dry-run`, actions appear as `Would remove` and `Dry run: would remove ...`.

#### JSON

Schema (`Problem` is defined in [`mods check`](check.md#json), `NestedOnlyMatch` in [`enable`](#json)):

```ts
type RemoveOutput = {
  action: "remove";
  outcome: "applied" | "dry_run" | "blocked" | "nested_only_matches";
  directory: string | null;
  dry_run: boolean;
  blocked: boolean;
  requires_confirm_all: boolean;
  items: {
    path: string;
    filename: string;
    size: number;
    enabled: boolean;
    status: "removed" | "would_remove";
  }[];
  impacts: Problem[];
  ignored_impacts: Problem[];
  nested_only_matches: NestedOnlyMatch[];
};
```

Example:

```json
{
  "action": "remove",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "requires_confirm_all": false,
  "items": [
    {
      "path": "/srv/mc/mods/sodium.jar",
      "filename": "sodium.jar",
      "size": 524288,
      "enabled": true,
      "status": "removed"
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### Notes

- **Full-directory confirmation**: With `-a` / `--all`, an interactive terminal displays the file count and total size and prompts for confirmation. Non-interactive runs and JSON mode require explicit `-y` / `--yes` (or `-f` / `--force`).
- **Dependency check scope**: Removing a subset of enabled `.jar` files checks whether remaining enabled mods lose a required dependency. Removing only `.jar.disabled` files or clearing the whole directory with `-a` skips dependency blocking.
- **Cache isolation and file boundaries**: Only regular `.jar` and `.jar.disabled` files directly inside the target directory are deleted; cache directories remain untouched.
