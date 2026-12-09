# CLI configuration management (`mcpm config`)

Inspect, read, atomically edit, merge-patch, validate, and query workspace configuration files from the command line. Running `mcpm config` against a Velocity node workspace automatically routes to Velocity configuration targets (or use [`mcpm node config`](../node/config-cli.md) directly).

```text
mcpm config [OPTIONS] [CONF] [COMMAND]
```

[简体中文](../../docs-zh/server/config-cli.md)

## Common arguments

### Target workspace

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Target server or node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |

### Target file `[CONF]`

Omitting `[CONF]` defaults to `conf`; omitting `[COMMAND]` defaults to `show`.

| `[CONF]` value | Alias | Server file | Node file |
| --- | --- | --- | --- |
| `conf` | `default` | `conf.toml` (strict schema validation) | `node.toml` (strict schema validation) |
| `launch` | — | `launch.toml` (strict schema validation) | Server only |
| `server` | `properties` | `server.properties` in the working directory (dynamic key-value) | Server only |
| `velocity` | — | Node only | `velocity.toml` in the working directory (dynamic TOML) |

See [Overview](../README.md) for global options.

---

## `mcpm config [CONF] show`

Display the entire configuration file in a structured view (alias `view`; default subcommand when omitted).

```text
mcpm config [CONF] [show] [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--show-secrets` | Display sensitive fields in plaintext (such as `rcon.password` in `server.properties`, which is redacted by default) |
| `-H`, `--headers` | Print a header row on the first line in **TSV** mode |
| `--columns <COLS>` | Select **TSV** output columns (comma-separated); combinable with `--column` |
| `--column <COL>` | Select a single **TSV** output column; repeatable |

### Examples

```sh
# View conf.toml (show omitted)
mcpm config

# View server.properties as TSV with headers
mcpm config server show --tsv -H

# Extract only the key and value columns in TSV
mcpm config server show --tsv -H --columns key,value

# Display server.properties with plaintext rcon.password
mcpm config server show --show-secrets

# Output launch.toml as a JSON object
mcpm config launch show --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Displays configuration keys and values grouped by section in declaration order |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Outputs 4-column leaf-node TSV; supports `-H` and `--columns` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
conf.toml at /srv/mc/survival/conf.toml
  version = 1
  [java]
    executable = "java"
  [jvm.heap]
    initial = "1G"
    maximum = "4G"
  [server]
    port = 25565
    nogui = true
```

#### TSV

Outputs each leaf node in declaration order across 4 default columns:

```text
key	value_type	value	redacted
version	integer	1	false
java.executable	string	java	false
jvm.heap.initial	string	1G	false
jvm.heap.maximum	string	4G	false
server.port	integer	25565	false
server.nogui	boolean	true	false
```

| Column | Description |
| --- | --- |
| `key` | Canonical key path (TOML segments containing dots are quoted; `server.properties` uses literal keys) |
| `value_type` | `string` / `integer` / `float` / `boolean` / `datetime` / `array` / `table` / `array_of_tables` |
| `value` | Raw text for scalars, single-line JSON for arrays and arrays of tables, `<redacted>` for masked items |
| `redacted` | `true` or `false` |

#### JSON

Schema definition:

```ts
type ConfigShowOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  data: Record<string, unknown>;
  raw: string | null; // null without --raw-file
  secrets_redacted: string[];
};
```

Example:

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "data": {
    "version": 1,
    "server": {
      "port": 25565,
      "nogui": true
    }
  },
  "raw": null,
  "secrets_redacted": []
}
```

### Notes

- **Empty tables and sensitive fields**: Console and JSON preserve explicit empty tables; TSV emits rows for leaf nodes only (passing `-H` still prints the header row when there are 0 data rows). `rcon.password` in `server.properties` is redacted as `<redacted>` by default; pass `--show-secrets` to view plaintext.

---

## `mcpm config [CONF] show --raw-file`

Output the raw on-disk text of the target configuration file directly for backup, diffing, or piping.

```text
mcpm config [CONF] show --raw-file [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--raw-file` | Output the raw on-disk text of the configuration file |
| `--show-secrets` | Display sensitive fields in plaintext (otherwise the `rcon.password` value in `server.properties` is shown as `<redacted>`) |

### Examples

```sh
# Export raw conf.toml to a backup file
mcpm config show --raw-file > conf.bak.toml

# Export server.properties with plaintext credentials
mcpm config server show --raw-file --show-secrets > server.bak.properties

# Retrieve both the configuration tree and raw text as JSON
mcpm config show --raw-file --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Outputs the raw file text directly |
| `json` | `--json` / `--format json` | Outputs a single JSON object with `raw` populated with the full text |

### Output format

#### Console

```toml
version = 1

[jvm.heap]
initial = "1G"
maximum = "4G"

[server]
port = 25565
nogui = true
```

#### JSON

Uses the same `ConfigShowOutput` schema as [`show`](#json), with `raw` holding the on-disk file text:

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "data": {
    "version": 1,
    "server": {
      "port": 25565,
      "nogui": true
    }
  },
  "raw": "version = 1\n\n[server]\nport = 25565\nnogui = true\n",
  "secrets_redacted": []
}
```

### Notes

- **When to use**: Use `--raw-file` to export a configuration file verbatim with comments intact; use `show` without `--raw-file` or `get` for per-key extraction or column filtering.

---

## `mcpm config [CONF] get`

Read one or more configuration entries by full key path, shortcut, or literal key name.

```text
mcpm config [CONF] get [OPTIONS] [KEY...]
```

### Options

| Option | Description |
| --- | --- |
| `[KEY...]` | Keys to read; required unless `-i` is passed |
| `-i`, `--stdin` | Read key names one per line from standard input (skipping blank lines) |
| `--default <VALUE>` | Fallback string value returned when a key is missing |

### Examples

```sh
# Read conf.toml fields by shortcut and full path
mcpm config get port jvm.heap.maximum

# Read multiple server.properties keys (explicit lookup of rcon.password returns plaintext)
mcpm config server get online-mode rcon.password

# Provide a default value when a key is absent
mcpm config server get motd --default "A Minecraft Server"

# Batch-read from standard input and output JSON
printf 'server.port\njvm.gc.collector\n' | mcpm config get -i --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Outputs canonical key paths and values in query order |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Scalars and arrays print as `<key> = <value>` (appending `(default)` when `--default` is used); subtables and arrays of tables expand indented under `<key>:`:

```text
server.port = 25565
jvm.heap.maximum = "4G"
```

```text
motd = "A Minecraft Server" (default)
```

#### JSON

Schema definition:

```ts
type ConfigGetOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  entries: {
    query: string;
    key: string;
    value_type: string;
    value: unknown;
    default_used: boolean;
  }[];
};
```

Example:

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "entries": [
    {
      "query": "port",
      "key": "server.port",
      "value_type": "integer",
      "value": 25565,
      "default_used": false
    }
  ]
}
```

### Notes

- **Missing keys**: When `--default` is omitted and any requested key is absent, the command reports the missing keys to `stderr` and exits with code `1`.
- **Key syntax**: TOML keys follow standard dotted syntax with quoted segments for keys containing dots (for example, `process.environment."JAVA.OPTS"`); `server.properties` treats the full string as a literal key name (such as `rcon.password`) and decodes only the requested keys.

---

## `mcpm config [CONF] set`

Atomically set, append to, or remove items from one or more configuration keys, writing to disk after validation while preserving existing comments, formatting, and file permissions.

```text
mcpm config [CONF] set [OPTIONS] <EXPR>...
```

### Options

| Option | Description |
| --- | --- |
| `<EXPR>...` | Assignment expression: `KEY=VALUE` (assign or replace), `KEY+=VALUE` (append to list), or `KEY-=VALUE` (remove from list) |
| `--type <TYPE>` | Value type: `auto` (default), `string`, `int`, `float`, `bool`, `toml`, or `json` (`server.properties` uses `auto` only) |
| `--create` | Create an external configuration file (`server.properties` or `velocity.toml`) first if it does not exist yet |
| `-f`, `--force` | Override safety guards (such as modifying `[cluster]`-managed routes in `velocity.toml`) |
| `--dry-run` | Validate and preview changes without writing to disk |
| `--show-secrets` | Display sensitive fields in plaintext in the change report |

### Examples

```sh
# Update server port and maximum heap in conf.toml
mcpm config set port=25566 jvm.heap.maximum=4G

# Append or remove an item in extra JVM arguments
mcpm config set jvm.extraArguments+=-XX:+AlwaysPreTouch
mcpm config set jvm.extraArguments-=-XX:+AlwaysPreTouch

# Update the launch entry in launch.toml
mcpm config launch set 'entry={type = "jar", path = "paper.jar"}'

# Create server.properties if absent and write settings
mcpm config server set online-mode=false max-players=50 --create

# Preview changes and output JSON
mcpm config set port=25567 --dry-run --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Outputs the change summary and diff on `stdout`, and running-instance notices and warnings on `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

`stdout` prints the operation header and indented change lines (`+` added, `~` modified, `-` removed; `--dry-run` adds a `[dry-run]` prefix):

```text
Updated conf.toml at /srv/mc/survival/conf.toml
  ~ server.port: 25565 -> 25566
  ~ jvm.heap.maximum: "2G" -> "4G"
```

When the server is running and changes are written to disk, `stderr` appends a notice:

```text
note: Minecraft server is currently running; restart it (or reload if supported) for changes to take effect.
```

#### JSON

Schema definition:

```ts
type ConfigMutateOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  created: boolean;
  changed: boolean;
  dry_run: boolean;
  running: boolean;
  changes: {
    key: string;
    op: "set" | "unset";
    before: unknown | null;
    after: unknown | null;
    redacted: boolean;
  }[];
  warnings: string[];
};
```

Example:

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "set",
      "before": 25565,
      "after": 25566,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **Validation and permissions**: Modifications to `conf.toml` and `launch.toml` undergo full combined validation; if validation fails, the original file remains unchanged. Writing a non-empty `rcon.password` to `server.properties` sets permissions to `0o600` on Unix.
- **Type inference**: Built-in strictly typed TOML files (`conf.toml`, `launch.toml`, `node.toml`) bind types according to their field schema. For `velocity.toml` under `--type auto`, existing keys retain their current type, while new keys recognize booleans, numbers, arrays/inline tables, and quoted strings, keeping other values as strings.

---

## `mcpm config [CONF] unset`

Atomically remove one or more configuration keys (aliases `del`, `rm`), preserving explicit `[section]` headers.

```text
mcpm config [CONF] unset [OPTIONS] [KEY...]
```

### Options

| Option | Description |
| --- | --- |
| `[KEY...]` | Keys to remove; required unless `-i` is passed |
| `-i`, `--stdin` | Read key names one per line from standard input (skipping blank lines) |
| `-f`, `--force` | Override safety guards |
| `--dry-run` | Validate and preview changes without writing to disk |

### Examples

```sh
# Remove the port override from conf.toml
mcpm config unset server.port

# Preview removing motd from server.properties
mcpm config server rm motd --dry-run

# Batch-remove keys from standard input
printf 'jvm.heap.initial\njvm.heap.maximum\n' | mcpm config unset -i
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Outputs the change summary and `- <key> (was <value>)` details on `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Updated conf.toml at /srv/mc/survival/conf.toml
  - server.port (was 25566)
```

#### JSON

Uses the same `ConfigMutateOutput` schema as [`set`](#json-3):

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "unset",
      "before": 25566,
      "after": null,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **Idempotent removal**: If a target key is absent, the command exits with code `0` and prints `No changes to ...` (`changed: false` in JSON). To remove an entire subtable, run `unset` on the subtable path directly.

---

## `mcpm config [CONF] patch`

Atomically merge configuration changes using standard **RFC 7396 JSON Merge Patch**: nested objects merge recursively, `null` removes keys, and scalars and arrays replace existing values.

```text
mcpm config [CONF] patch [OPTIONS] ([PATCH] | --file <PATH> | -i | --stdin)
```

### Options

| Option | Description |
| --- | --- |
| `[PATCH]` | Inline JSON Merge Patch object string; mutually exclusive with `--file` and `-i` |
| `--file <PATH>` | Read the JSON Merge Patch object from a local file; mutually exclusive with `[PATCH]` and `-i` |
| `-i`, `--stdin` | Read the JSON Merge Patch object from standard input; mutually exclusive with `[PATCH]` and `--file` |
| `--create` | Create an external configuration file first if it does not exist yet |
| `-f`, `--force` | Override safety guards |
| `--dry-run` | Validate and preview changes without writing to disk |
| `--show-secrets` | Display sensitive fields in plaintext in the change report |

### Examples

```sh
# Merge an inline patch updating port and maximum heap
mcpm config patch '{"server":{"port":25570},"jvm":{"heap":{"maximum":"6G"}}}'

# Apply a patch from a file in dry-run mode
mcpm config patch --file ./tuning.json --dry-run

# Update server.properties from stdin and remove rcon.password
echo '{"motd":"Welcome","rcon.password":null}' | mcpm config server patch -i --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Outputs the change summary and diff on `stdout`, and running-instance notices and warnings on `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Updated conf.toml at /srv/mc/survival/conf.toml
  ~ server.port: 25565 -> 25570
  ~ jvm.heap.maximum: "4G" -> "6G"
```

#### JSON

Uses the same `ConfigMutateOutput` schema as [`set`](#json-3):

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "server.port",
      "op": "set",
      "before": 25565,
      "after": 25570,
      "redacted": false
    },
    {
      "key": "jvm.heap.maximum",
      "op": "set",
      "before": "4G",
      "after": "6G",
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **`server.properties` patch structure**: Accepts flat JSON objects only (with string or `null` values).
- **Atomic writes**: The entire patch is validated before writing to disk; if validation fails, the original file remains unchanged.

---

## `mcpm config [CONF] validate`

Read-only validation of a single configuration file, or all configuration files in the current workspace with `--all` (alias `check`).

```text
mcpm config [CONF] validate [--all]
```

### Options

| Option | Description |
| --- | --- |
| `--all` | Validate all workspace configuration files at once (Server: `conf.toml`, `launch.toml`, `server.properties`; Node: `node.toml`, `velocity.toml`) |

### Examples

```sh
# Validate conf.toml
mcpm config validate

# Validate all server configuration files at once
mcpm config validate --all

# Validate server.properties and output JSON
mcpm config server check --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays validation status and error details per file |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal, marks file states with `✓`, `-`, and `✗`:

```text
✓ conf.toml          valid    /srv/mc/survival/conf.toml
✓ launch.toml        valid    /srv/mc/survival/launch.toml
- server.properties  missing  /srv/mc/survival/server.properties
```

When redirected (non-terminal), uses `[OK]`, `[MISSING]`, and `[INVALID]` tags:

```text
[OK] conf.toml  /srv/mc/survival/conf.toml
[OK] launch.toml  /srv/mc/survival/launch.toml
[MISSING] server.properties  /srv/mc/survival/server.properties
```

#### JSON

Schema definition:

```ts
type ConfigValidateOutput = {
  domain: "server" | "node";
  valid: boolean;
  files: {
    target: "conf" | "launch" | "server" | "velocity";
    file: string | null; // null when launch.toml / node.toml prevents resolving the path
    exists: boolean | null; // null when path resolution or filesystem inspection fails
    valid: boolean;
    errors: string[];
  }[];
};
```

Example:

```json
{
  "domain": "server",
  "valid": true,
  "files": [
    {
      "target": "conf",
      "file": "/srv/mc/survival/conf.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "launch",
      "file": "/srv/mc/survival/launch.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "server",
      "file": "/srv/mc/survival/server.properties",
      "exists": false,
      "valid": true,
      "errors": []
    }
  ]
}
```

### Notes

- **Optional external files**: With `--all`, an absent `server.properties` or `velocity.toml` is reported as `exists: false, valid: true`. Explicit single-file validation reports a missing file as invalid.
- **Failure exit code**: When invalid configuration is found, the command outputs the full validation report and exits with code `1`.

---

## `mcpm config [CONF] schema`

Query known field paths, types, allowed enum or custom values, required/read-only/variant availability markers, and shortcuts for the target configuration file (alias `fields`).

```text
mcpm config [CONF] schema [PREFIX]
```

### Options

| Option | Description |
| --- | --- |
| `[PREFIX]` | Optional field path prefix, array-of-tables item path (such as `restart_on`, `restart_on[]`, `restart_on[].delay`), dynamic map path, or shortcut filter (such as `jvm`, `server`, `entry`) |

### Examples

```sh
# List all field definitions for conf.toml
mcpm config schema

# View fields under jvm only
mcpm config schema jvm

# Inspect all [[restart_on]] rule fields and their applicable modes
mcpm config schema restart_on

# Export the launch.toml field schema as JSON
mcpm config launch fields --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays field paths, types, required/conditional-required/optional/read-only markers, `[Available ...]` variant availability, shortcuts, and descriptions |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Schema for conf.toml (strict)
  server.port  u16  [optional]  (port, p)
    Server listen port override.
  server.nogui  boolean  [optional]
    Pass nogui to suppress the server GUI window.
  restart_on  array_of_tables  [optional]
    Auto-restart policy rules evaluated when the process exits.
  restart_on[].exit_type  exit_matchers(crash|watchdog|other_crash|exit|killed_by_user|killed_by_kacco|any)  [optional]  [Available simple|backoff]
    Exit kind matcher or list of matchers (default: crash).
  restart_on[].condition  string  [required]  [Available custom]
    CEL boolean expression evaluated on process exit.
```

Fields that are required only for a subset of their applicable variants (such as `entry.mainClass` in `launch.toml`) display `[required: class]  [Available class|module]`.

#### JSON

Schema definition:

```ts
type ConfigSchemaOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  strict: boolean;
  fields: {
    path: string;
    field_type: string;
    required: boolean;
    required_for: string[] | null;
    read_only: boolean;
    shortcut: string | null;
    shortcut_short: string | null;
    enum_values: string[] | null;
    available_for: string[] | null;
    description: string;
  }[];
};
```

Example:

```json
{
  "domain": "server",
  "target": "conf",
  "file": "/srv/mc/survival/conf.toml",
  "strict": true,
  "fields": [
    {
      "path": "server.port",
      "field_type": "u16",
      "required": false,
      "required_for": null,
      "read_only": false,
      "shortcut": "port",
      "shortcut_short": "p",
      "enum_values": null,
      "available_for": null,
      "description": "Server listen port override."
    },
    {
      "path": "restart_on[].condition",
      "field_type": "string",
      "required": true,
      "required_for": null,
      "read_only": false,
      "shortcut": null,
      "shortcut_short": null,
      "enum_values": null,
      "available_for": ["custom"],
      "description": "CEL boolean expression evaluated on process exit."
    }
  ]
}
```

### Notes

- **Strict and dynamic schemas**: `conf.toml`, `launch.toml`, and `node.toml` use strict schemas (`strict: true`); `server.properties` and `velocity.toml` use dynamic schemas (`strict: false`) accepting arbitrary valid key names.
- **Arrays of tables and polymorphic fields**:
  - `[[restart_on]]` rule item fields use the `restart_on[].<field>` path notation;
  - Fields valid only in specific modes or variants report `available_for` (rendered as `[Available <type1>|<type2>]` in Console output);
  - Fields required only for a subset of their valid variants report `required_for` (rendered as `[required: <type>]` in Console output).

---

## `mcpm config [CONF] path`

Resolve and output the physical path and existence status of the target configuration file on the target host.

```text
mcpm config [CONF] path
```

### Options

Uses only the common `-s`/`--server` option, target file `[CONF]`, and global options.

### Examples

```sh
# Open conf.toml in an editor using its resolved path
vim "$(mcpm config path)"

# Query the path and existence status of server.properties
mcpm config server path --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints only the single-line path on `stdout`; prints a note to `stderr` if the file does not exist yet |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

`stdout` prints the single-line physical path:

```text
/srv/mc/survival/server.properties
```

When the file does not exist yet, `stderr` prints a single-line notice:

```text
note: configuration file does not exist yet
```

#### JSON

Schema definition:

```ts
type ConfigPathOutput = {
  domain: "server" | "node";
  target: "conf" | "launch" | "server" | "velocity";
  file: string;
  exists: boolean;
};
```

Example:

```json
{
  "domain": "server",
  "target": "server",
  "file": "/srv/mc/survival/server.properties",
  "exists": false
}
```

### Notes

- **Command-substitution friendly**: Exits with code `0` even when the file does not exist yet, keeping `stdout` as a clean path for scripts and editors.
