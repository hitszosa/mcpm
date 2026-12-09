# CLI configuration management (`mcpm node config`)

View, read, atomically update, merge-patch, validate, and inspect [`node.toml`](config.md) and `velocity.toml` for a Velocity node from the command line. Also reachable via top-level `mcpm config` auto-routing.

```text
mcpm node config [OPTIONS] [CONF] [COMMAND]
```

[简体中文](../../docs-zh/node/config-cli.md)

## Shared parameters

### Target workspace

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Target Velocity node directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |

### Target file `[CONF]`

When `[CONF]` is omitted, it defaults to `conf` (`node.toml`). When `[COMMAND]` is omitted, `show` runs by default.

| `[CONF]` value | Aliases | Target file |
| --- | --- | --- |
| `conf` | `default`, `node` | `node.toml` (strict schema validation) |
| `velocity` | — | `velocity.toml` in the working directory (dynamic TOML with cluster route protection) |

See the [overview](../README.md) for global options.

---

## `mcpm node config [CONF] show`

Display the entire `node.toml` or `velocity.toml` in a structured view (alias `view`; default subcommand when omitted).

```text
mcpm node config [CONF] [show] [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--show-secrets` | Display plaintext values for sensitive fields (redacted by default) |
| `-H`, `--headers` | Emit a header row as the first line in **TSV** mode |
| `--columns <COLS>` | Select **TSV** output columns (comma-separated); combinable with `--column` |
| `--column <COL>` | Select a single **TSV** output column (repeatable) |

### Examples

```sh
# View node.toml (omitting show)
mcpm node config -s ./proxy

# View velocity.toml as TSV with headers
mcpm node config -s ./proxy velocity show --tsv -H

# Extract only key and value columns in TSV
mcpm node config -s ./proxy velocity show --tsv -H --columns key,value

# Output the full configuration as JSON
mcpm node config -s ./proxy show --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Displays keys and values grouped by section in declaration order |
| `tsv` | Redirect default (subject to `non_tty_format`), `--tsv` | Outputs 4-column leaf-node TSV; supports `-H` and `--columns` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
node.toml at /srv/proxy/node.toml
  version = 1
  [entry]
    type = "jar"
    path = "velocity.jar"
  [jvm]
    maximumHeap = "1G"
  [proxy]
    port = 25577
```

#### TSV

Outputs each leaf node in declaration order across 4 default columns:

```text
key	value_type	value	redacted
version	integer	1	false
entry.type	string	jar	false
entry.path	string	velocity.jar	false
jvm.maximumHeap	string	1G	false
proxy.port	integer	25577	false
```

| Column | Description |
| --- | --- |
| `key` | Canonical dotted TOML key path |
| `value_type` | `string` / `integer` / `float` / `boolean` / `datetime` / `array` / `table` / `array_of_tables` |
| `value` | Raw text for scalars; single-line JSON for arrays and arrays of tables |
| `redacted` | `true` or `false` |

#### JSON

Schema:

```ts
type ConfigShowOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  data: Record<string, unknown>;
  raw: string | null; // null without --raw-file
  secrets_redacted: string[];
};
```

Example:

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "data": {
    "version": 1,
    "entry": {
      "type": "jar",
      "path": "velocity.jar"
    },
    "proxy": {
      "port": 25577
    }
  },
  "raw": null,
  "secrets_redacted": []
}
```

### Notes

- **Empty tables**: Console and JSON preserve explicit empty tables (such as `[forced-hosts]`). TSV emits data rows for leaf nodes only (passing `-H` with 0 data rows still emits the header row).

---

## `mcpm node config [CONF] show --raw-file`

Output the raw on-disk contents of `node.toml` or `velocity.toml` directly for backups, diffs, or piping.

```text
mcpm node config [CONF] show --raw-file [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--raw-file` | Output the raw on-disk configuration file text |
| `--show-secrets` | Display plaintext values for sensitive fields |

### Examples

```sh
# Export raw velocity.toml to a backup file
mcpm node config -s ./proxy velocity show --raw-file > velocity.bak.toml

# Retrieve both parsed data and raw text as JSON
mcpm node config -s ./proxy show --raw-file --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints the raw file contents directly |
| `json` | `--json` / `--format json` | Outputs a single JSON object with `raw` populated with the file text |

### Output format

#### Console

```toml
version = 1

[entry]
type = "jar"
path = "velocity.jar"

[proxy]
port = 25577
```

#### JSON

Uses the same `ConfigShowOutput` schema as [`show`](#json), with `raw` containing the on-disk text:

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "data": {
    "version": 1,
    "entry": {
      "type": "jar",
      "path": "velocity.jar"
    },
    "proxy": {
      "port": 25577
    }
  },
  "raw": "version = 1\n\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n\n[proxy]\nport = 25577\n",
  "secrets_redacted": []
}
```

### Notes

- **When to use**: Ideal for exporting a configuration file with its comments intact. Use `show` without `--raw-file` or `get` when extracting individual keys or selecting columns.

---

## `mcpm node config [CONF] get`

Read one or more configuration keys by full key path or shortcut name.

```text
mcpm node config [CONF] get [OPTIONS] [KEY...]
```

### Options

| Option | Description |
| --- | --- |
| `[KEY...]` | Key paths or shortcuts to read; required unless `-i` is passed |
| `-i`, `--stdin` | Read key names line by line from stdin |
| `--default <VALUE>` | Fallback string value returned when a key is missing |

### Examples

```sh
# Read the proxy port override via its shortcut
mcpm node config -s ./proxy get port

# Read multiple keys from velocity.toml at once
mcpm node config -s ./proxy velocity get bind show-max-players

# Provide a fallback value if a key is missing
mcpm node config -s ./proxy velocity get motd --default "Velocity Proxy"

# Read as JSON
mcpm node config -s ./proxy get port --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints canonical key paths and values in query order |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Scalars and arrays print as `<key> = <value>` (appending `(default)` when `--default` is used); sub-tables and arrays of tables expand indented under `<key>:`:

```text
proxy.port = 25577
```

```text
motd = "Velocity Proxy" (default)
```

#### JSON

Schema:

```ts
type ConfigGetOutput = {
  domain: "node";
  target: "conf" | "velocity";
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
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "entries": [
    {
      "query": "port",
      "key": "proxy.port",
      "value_type": "integer",
      "value": 25577,
      "default_used": false
    }
  ]
}
```

### Notes

- **Missing keys**: When `--default` is omitted and any queried key does not exist, the missing key is reported on `stderr` and the command exits with code `1`.

---

## `mcpm node config [CONF] set`

Atomically set, append to, or remove elements from one or more configuration keys. Writes to disk only after validation succeeds, preserving comments, formatting, and file permissions.

```text
mcpm node config [CONF] set [OPTIONS] <EXPR>...
```

### Options

| Option | Description |
| --- | --- |
| `<EXPR>...` | Assignment expressions: `KEY=VALUE`, `KEY+=VALUE`, or `KEY-=VALUE` |
| `--type <TYPE>` | Value type: `auto` (default), `string`, `int`, `float`, `bool`, `toml`, `json` |
| `--create` | Extract the default template from the Velocity JAR to create `velocity.toml` if it does not exist yet |
| `-f`, `--force` | Allow modifying `[cluster]`-managed `velocity.toml` route keys or `servers.try` |
| `--dry-run` | Validate and preview changes without writing to disk |
| `--show-secrets` | Display plaintext values for sensitive fields in change output |

### Examples

```sh
# Update port and maximum heap in node.toml
mcpm node config -s ./proxy set port=25577 jvm.maximumHeap=1G

# Write a cluster server entry into node.toml
mcpm node config -s ./proxy set 'cluster.servers.lobby={path = "../lobby", port = "auto"}'

# Create velocity.toml from template if absent, then modify it
mcpm node config -s ./proxy velocity set show-max-players=500 --create

# Preview changes without writing to disk
mcpm node config -s ./proxy set port=25578 --dry-run

# Force-edit cluster-managed servers.try and output JSON
mcpm node config -s ./proxy velocity set 'servers.try=["lobby","fallback"]' -f --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints change summary and diff to `stdout`; running notices and warnings to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Prints an action header and indented diff lines (`+` added, `~` modified, `-` removed; prefixed with `[dry-run]` under `--dry-run`) to `stdout`:

```text
Updated velocity.toml at /srv/proxy/velocity.toml
  ~ show-max-players: 500 -> 1000
```

When the node is running and changes are written to disk, `stderr` prints a notice:

```text
note: Velocity node is currently running; run `reload` or restart it for changes to take effect.
```

#### JSON

Schema:

```ts
type ConfigMutateOutput = {
  domain: "node";
  target: "conf" | "velocity";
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
  "domain": "node",
  "target": "velocity",
  "file": "/srv/proxy/velocity.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": true,
  "changes": [
    {
      "key": "show-max-players",
      "op": "set",
      "before": 500,
      "after": 1000,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **Cluster route protection**: When `[cluster]` is enabled in `node.toml`, editing managed `velocity.toml` route keys or `cluster.try`-managed `servers.try` requires `-f`/`--force`.
- **Type parsing**: With `--type auto` on `velocity.toml`, existing keys preserve their current type; new keys recognize booleans, decimal numbers, TOML arrays/inline tables, and quoted strings, falling back to strings for other values. Use `--type` to force a specific type.

---

## `mcpm node config [CONF] unset`

Atomically delete one or more configuration keys (aliases `del`, `rm`), preserving explicit empty `[section]` headers (such as `[servers]` and `[forced-hosts]`).

```text
mcpm node config [CONF] unset [OPTIONS] [KEY...]
```

### Options

| Option | Description |
| --- | --- |
| `[KEY...]` | Keys to delete; required unless `-i` is passed |
| `-i`, `--stdin` | Read key names line by line from stdin |
| `-f`, `--force` | Allow deleting `[cluster]`-managed `velocity.toml` route keys |
| `--dry-run` | Validate and preview changes without writing to disk |

### Examples

```sh
# Delete the proxy port override
mcpm node config -s ./proxy unset proxy.port

# Delete a dotted forced-hosts entry
mcpm node config -s ./proxy velocity rm forced-hosts."legacy.example.com"
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints change summary and `- <key> (was <value>)` lines to `stdout` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Updated node.toml at /srv/proxy/node.toml
  - proxy.port (was 25577)
```

#### JSON

Uses the same `ConfigMutateOutput` schema as [`set`](#json-3):

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "proxy.port",
      "op": "unset",
      "before": 25577,
      "after": null,
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **Idempotent removal**: When target keys do not exist, the command exits with code `0` and prints `No changes to ...` (`changed: false` in JSON).

---

## `mcpm node config [CONF] patch`

Atomically merge configuration updates using **RFC 7396 JSON Merge Patch**: nested objects merge recursively, `null` deletes keys, and scalars and arrays replace existing values.

```text
mcpm node config [CONF] patch [OPTIONS] ([PATCH] | --file <PATH> | -i | --stdin)
```

### Options

| Option | Description |
| --- | --- |
| `[PATCH]` | Inline JSON Merge Patch string; mutually exclusive with `--file` and `-i` |
| `--file <PATH>` | Read JSON Merge Patch from a file; mutually exclusive with `[PATCH]` and `-i` |
| `-i`, `--stdin` | Read JSON Merge Patch from stdin; mutually exclusive with `[PATCH]` and `--file` |
| `--create` | Extract the default template from the Velocity JAR to create `velocity.toml` if it does not exist yet |
| `-f`, `--force` | Allow modifying `[cluster]`-managed `velocity.toml` route keys |
| `--dry-run` | Validate and preview changes without writing to disk |
| `--show-secrets` | Display plaintext values for sensitive fields in change output |

### Examples

```sh
# Merge port and maximum heap inline
mcpm node config -s ./proxy patch '{"proxy":{"port":25577},"jvm":{"maximumHeap":"2G"}}'

# Apply a patch file to velocity.toml
mcpm node config -s ./proxy velocity patch --file ./velocity-patch.json --create

# Apply a patch from stdin and output JSON
echo '{"proxy":{"port":null}}' | mcpm node config -s ./proxy patch -i --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints change summary and diff to `stdout`; running notices and warnings to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Updated node.toml at /srv/proxy/node.toml
  + proxy.port = 25577
  ~ jvm.maximumHeap: "1G" -> "2G"
```

#### JSON

Uses the same `ConfigMutateOutput` schema as [`set`](#json-3):

```json
{
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "created": false,
  "changed": true,
  "dry_run": false,
  "running": false,
  "changes": [
    {
      "key": "proxy.port",
      "op": "set",
      "before": null,
      "after": 25577,
      "redacted": false
    },
    {
      "key": "jvm.maximumHeap",
      "op": "set",
      "before": "1G",
      "after": "2G",
      "redacted": false
    }
  ],
  "warnings": []
}
```

### Notes

- **Atomic writes**: The merged document is written to disk in a single step after full validation passes; if validation fails, the original file remains unchanged.

---

## `mcpm node config [CONF] validate`

Validate `node.toml` or `velocity.toml` in read-only mode, or validate all node configuration files together with `--all` (alias `check`).

```text
mcpm node config [CONF] validate [--all]
```

### Options

| Option | Description |
| --- | --- |
| `--all` | Validate both `node.toml` and `velocity.toml` in one pass |

### Examples

```sh
# Validate node.toml
mcpm node config -s ./proxy validate

# Validate both node.toml and velocity.toml
mcpm node config -s ./proxy validate --all

# Output validation results as JSON
mcpm node config -s ./proxy validate --all --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Reports per-file validation status and error details |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal, marks each file with `✓`, `-`, or `✗`:

```text
✓ node.toml      valid    /srv/proxy/node.toml
- velocity.toml  missing  /srv/proxy/velocity.toml
```

When redirected (non-terminal), uses `[OK]`, `[MISSING]`, and `[INVALID]` tags:

```text
[OK] node.toml  /srv/proxy/node.toml
[MISSING] velocity.toml  /srv/proxy/velocity.toml
```

#### JSON

Schema:

```ts
type ConfigValidateOutput = {
  domain: "node";
  valid: boolean;
  files: {
    target: "conf" | "velocity";
    file: string | null; // null when node.toml prevents resolving the path
    exists: boolean | null; // null when path resolution or filesystem inspection fails
    valid: boolean;
    errors: string[];
  }[];
};
```

Example:

```json
{
  "domain": "node",
  "valid": true,
  "files": [
    {
      "target": "conf",
      "file": "/srv/proxy/node.toml",
      "exists": true,
      "valid": true,
      "errors": []
    },
    {
      "target": "velocity",
      "file": "/srv/proxy/velocity.toml",
      "exists": false,
      "valid": true,
      "errors": []
    }
  ]
}
```

### Notes

- **Missing `velocity.toml`**: Under `--all`, an ungenerated `velocity.toml` is recorded as `exists: false, valid: true`. Running `velocity validate` explicitly when the file is absent reports it as invalid.
- **Failure exit code**: When any configuration file is invalid, prints the full validation report and exits with code `1`.

---

## `mcpm node config [CONF] schema`

Inspect field definitions, types, enum or custom choices, variant availability markers, and shortcuts for `node.toml` (strict schema) or `velocity.toml` (dynamic schema) (alias `fields`).

```text
mcpm node config [CONF] schema [PREFIX]
```

### Options

| Option | Description |
| --- | --- |
| `[PREFIX]` | Optional field path prefix, array-of-tables item path (such as `restart_on`, `restart_on[]`), concrete dynamic map path (such as `cluster.servers.lobby.port`), or shortcut filter (such as `cluster`, `jvm`, `proxy`) |

### Examples

```sh
# List all field definitions in node.toml
mcpm node config -s ./proxy schema

# Filter fields under cluster (concrete route names also match wildcard fields)
mcpm node config -s ./proxy schema cluster
mcpm node config -s ./proxy schema cluster.servers.lobby.port

# Inspect [[restart_on]] auto-restart rule fields for Velocity nodes
mcpm node config -s ./proxy schema restart_on

# Export field schema as JSON
mcpm node config -s ./proxy schema proxy --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays field names, types, required/conditional-required/optional markers, `[Available ...]` variant availability, shortcuts, and descriptions |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

```text
Schema for node.toml (strict)
  proxy.port  u16  [optional]  (port, p)
    Velocity proxy listen port override.
  proxy.extraArguments  list<string>  [optional]
    Additional Velocity CLI arguments appended after generated options.
  cluster.servers.*.port  port_policy  [required]  [Available managed]
    Mandatory port policy (`"inherit"`, `"auto"`, or `1..=65535`).
  restart_on[].exit_type  exit_matchers(crash|exit|killed_by_user|killed_by_kacco|any)  [optional]  [Available simple|backoff]
    Exit kind matcher or list of matchers (default: crash).
```

#### JSON

Schema:

```ts
type ConfigSchemaOutput = {
  domain: "node";
  target: "conf" | "velocity";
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
  "domain": "node",
  "target": "conf",
  "file": "/srv/proxy/node.toml",
  "strict": true,
  "fields": [
    {
      "path": "proxy.port",
      "field_type": "u16",
      "required": false,
      "required_for": null,
      "read_only": false,
      "shortcut": "port",
      "shortcut_short": "p",
      "enum_values": null,
      "available_for": null,
      "description": "Velocity proxy listen port override."
    },
    {
      "path": "cluster.servers.*.port",
      "field_type": "port_policy",
      "required": true,
      "required_for": null,
      "read_only": false,
      "shortcut": null,
      "shortcut_short": null,
      "enum_values": null,
      "available_for": ["managed"],
      "description": "Mandatory port policy (`\"inherit\"`, `\"auto\"`, or `1..=65535`)."
    }
  ]
}
```

### Notes

- **Dynamic files**: `velocity.toml` is a dynamic TOML file (`strict: false`) that accepts arbitrary valid TOML keys.
- **Arrays of tables and polymorphic fields**:
  - `[[restart_on]]` rule item fields use `restart_on[].<field>` paths; on Velocity nodes, `restart_on[].exit_type` lists only `crash|exit|killed_by_user|killed_by_kacco|any`;
  - Fields valid only in specific variants or modes (such as `[entry]`, `[cluster.servers.*]`, and `[[restart_on]]`) report `available_for` (rendered as `[Available ...]` in Console output);
  - Fields required only for a subset of their valid variants (such as `entry.mainClass`, required for `class` and optional for `module`) separately report `required_for` (rendered as `[required: ...]` in Console output); when a field is unconditionally required or optional across its valid variants, `required_for` is `null`.

---

## `mcpm node config [CONF] path`

Resolve and print the physical path and existence status of `node.toml` or `velocity.toml` on the host.

```text
mcpm node config [CONF] path
```

### Options

Uses only the shared `-s`/`--server` option, target file `[CONF]`, and global options.

### Examples

```sh
# Open node.toml using its resolved path
vim "$(mcpm node config -s ./proxy path)"

# Query velocity.toml path and existence as JSON
mcpm node config -s ./proxy velocity path --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints a single path line to `stdout`; prints a note to `stderr` if the file does not exist yet |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

Prints the single physical path to `stdout`:

```text
/srv/proxy/velocity.toml
```

When the file does not exist yet, prints a single-line notice to `stderr`:

```text
note: configuration file does not exist yet
```

#### JSON

Schema:

```ts
type ConfigPathOutput = {
  domain: "node";
  target: "conf" | "velocity";
  file: string;
  exists: boolean;
};
```

Example:

```json
{
  "domain": "node",
  "target": "velocity",
  "file": "/srv/proxy/velocity.toml",
  "exists": false
}
```

### Notes

- **Command-substitution friendly**: Exits with code `0` even when the file does not exist yet, keeping `stdout` as a single path line for direct use in scripts and editors.
