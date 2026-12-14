# Server mod lifecycle (`enable`, `disable`, `remove`)

Enable, disable, or safely delete outer mod archives in a registered server's `mods/` directory, automatically checking newly introduced dependency impacts using the server's declared loader and runtime components. For standalone directories, see [`mcpm-tools mods` lifecycle commands](../../mods/lifecycle.md).

[简体中文](../../../docs-zh/server/mods/lifecycle.md)

---

## `mcpm mods enable`

Rename `.jar.disabled` files in the server's `mods/` directory to `.jar`, checking beforehand against the server runtime environment whether enabling introduces missing required dependencies, incompatible versions, conflicts, or duplicate top-level mod IDs.

```text
mcpm mods enable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `-f`, `--force` | Proceed despite detected dependency impacts and allow replacing an existing regular file at the target path |
| `-n`, `--dry-run` | Preview state changes and detected dependency impacts without modifying files on disk |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` | Skip read-only cache lookups and parse archives directly |

See [README](../../README.md) for global options.

### Examples

```sh
# Enable a specific mod on the server
mcpm mods enable -s ./server sodium

# Preview enabling and dependency impacts with dry-run
mcpm mods enable -s ./server --file sodium-fabric.jar.disabled -n

# Force-enable all disabled mods and output JSON
mcpm mods enable -s ./server -a -f --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file status lines and summary; prompts for confirmation on an interactive terminal when dependency impacts are detected |
| `json` | `--json` / `--format json` | Single `ServerSetEnabledOutput` JSON object |

### Output format

#### Console

```text
Enabled sodium-fabric.jar.disabled -> sodium-fabric.jar

Enabled 1 mod(s). (0 already enabled)
```

#### JSON

Schema (`Problem` is defined in [`mcpm mods check`](check.md#json)):

```ts
type ServerSetEnabledOutput = {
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
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/server/mods/sodium-fabric.jar.disabled",
      "target_path": "/srv/server/mods/sodium-fabric.jar",
      "source_filename": "sodium-fabric.jar.disabled",
      "target_filename": "sodium-fabric.jar",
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

- **Incremental dependency checks**: Automatically injects the server's declared loader and runtime components (Minecraft and loader versions), flagging only issues newly introduced by this operation.
- **Idempotency and safety boundaries**: Already-enabled targets report `already_enabled`. When a query matches only a nested mod, specify the outer archive explicitly via `--file <OUTER_JAR>`. `blocked` and `nested_only_matches` exit with code `1`.

---

## `mcpm mods disable`

Rename `.jar` files in the server's `mods/` directory to `.jar.disabled`, checking beforehand whether remaining enabled mods would lose a required dependency.

```text
mcpm mods disable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Target mod selectors; at least one is required |
| `-f`, `--force` | Proceed despite detected dependency impacts and allow replacing an existing regular `.jar.disabled` file |
| `-n`, `--dry-run` | Preview state changes and detected dependency impacts without modifying files on disk |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` | Skip read-only cache lookups and parse archives directly |

See [README](../../README.md) for global options.

### Examples

```sh
# Disable a specific mod
mcpm mods disable -s ./server sodium

# Preview disabling impact with dry-run
mcpm mods disable -s ./server --modid iris -n

# Force-disable multiple mods by mod ID via stdin
printf '%s\n' sodium iris | mcpm mods disable -s ./server --input modid -f
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file status lines and summary; prompts for confirmation on an interactive terminal when dependency impacts are detected |
| `json` | `--json` / `--format json` | Single `ServerSetEnabledOutput` JSON object (`action` is `"disable"`) |

### Output format

#### Console

```text
Disabled sodium-fabric.jar -> sodium-fabric.jar.disabled

Disabled 1 mod(s). (0 already disabled)
```

#### JSON

Uses the same `ServerSetEnabledOutput` schema as [`enable`](#json):

```ts
type ServerDisableOutput = ServerSetEnabledOutput;
```

```json
{
  "action": "disable",
  "outcome": "applied",
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/server/mods/sodium-fabric.jar",
      "target_path": "/srv/server/mods/sodium-fabric.jar.disabled",
      "source_filename": "sodium-fabric.jar",
      "target_filename": "sodium-fabric.jar.disabled",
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

- **Idempotency and impact checks**: Already-disabled targets report `already_disabled`; only newly missing required dependencies of remaining enabled mods block the operation.

---

## `mcpm mods remove`

Safely delete regular outer mod files (`.jar` and `.jar.disabled`, alias `rm`) directly inside the server's `mods/` directory without modifying mod cache entries.

```text
mcpm mods remove [OPTIONS] [INPUT]...
mcpm mods rm [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Target mod selectors; at least one is required |
| `-y`, `--yes` | Confirm full-directory deletion with `-a` / `--all` (required in non-interactive or JSON mode) |
| `-f`, `--force` | Proceed despite detected dependency impacts and also confirm `-a` / `--all` |
| `-n`, `--dry-run` | Preview files to delete and dependency impacts without deleting anything |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent identifications during dependency impact analysis |
| `--no-cache` | Skip read-only cache lookups and parse archives directly |

See [README](../../README.md) for global options.

### Examples

```sh
# Remove a specific mod
mcpm mods remove -s ./server sodium

# Preview deletion and output JSON
mcpm mods rm -s ./server --file fabric-api.jar -n --json

# Confirm removing all mods from the server's mods/ directory
mcpm mods remove -s ./server -a -y
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file removal status, size, enabled state, and total size summary |
| `json` | `--json` / `--format json` | Single `ServerRemoveOutput` JSON object |

### Output format

#### Console

```text
Removed sodium.jar (512.00KiB (524288 bytes), enabled)

Removed 1 mod file(s). (512.00KiB (524288 bytes))
```

#### JSON

Schema (`Problem` is defined in [`mcpm mods check`](check.md#json), `NestedOnlyMatch` in [`enable`](#json)):

```ts
type ServerRemoveOutput = {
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
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "requires_confirm_all": false,
  "items": [
    {
      "path": "/srv/server/mods/sodium.jar",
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

- **Full-directory confirmation and dependency checks**: Removing a subset of enabled `.jar` files checks remaining enabled mods' required dependencies against the server runtime environment; removing only `.jar.disabled` files or clearing the directory with `-a` skips dependency blocking. Using `-a` / `--all` in non-interactive or JSON mode requires explicit `-y` / `--yes` (or `-f` / `--force`).
