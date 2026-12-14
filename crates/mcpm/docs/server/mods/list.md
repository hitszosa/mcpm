# Server mod list (`mcpm mods list`)

Interactively browse or list mod declarations, versions, enabled status, and loader metadata in a registered server's `mods/` directory. For standalone directories, see [`mcpm-tools mods list`](../../mods/list.md).

[简体中文](../../../docs-zh/server/mods/list.md)

---

## `mcpm mods list`

Scan the server's `mods/` directory using the server's declared loader, supporting optional pre-selection by file, mod ID, or name, expression filtering, and background remote source identification in TUI mode.

```text
mcpm mods list [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` | Optional target queries (matched in order by filename, exact mod ID, and exact display name); redirected stdin appends one item per line; lists all mods when omitted |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Pre-select by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Explicitly select all mod files; mutually exclusive with explicit queries |
| `-F`, `--filter <FILTER>` | Filter displayed rows by expression; see [Filter syntax](../../mods/filter.md) |
| `-E`, `--expanded` | Expand all branches by default in TUI; list every declaration and nested mod in Console, TSV, and JSON |
| `--index-type <TYPE>` | Numbering layout in Console and TUI: `flat` (default) or `tree` |
| `--path-style <STYLE>` | Nested archive path format: `full` (default), `inner`, or `outer` |
| `--width <WIDTH>` | Explicit Console layout width (`1`–`65535`) |
| `-p`, `--parallelism <COUNT>` | Maximum outer archives read concurrently; defaults to `10` |
| `-P`, `--identify-parallelism <COUNT>` | TUI only: maximum concurrent remote identification requests for outer archives; defaults to `10` |
| `--source <SOURCE>` / `--sources <SOURCES>` | TUI only: remote sources used for background identification (for example `modrinth`, `curseforge`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | TUI only: override mirror routing order and timeouts on the execution host |
| `--no-cache` | Skip read-only cache lookups and parse files directly |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <INMVFSL>` | Single-letter column selection: `I`=index, `N`=name, `M`=modid, `V`=version, `F`=filename, `S`=status, `L`=loaders |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select output columns; merged with `-C` |

See [README](../../README.md) for global options.

### Examples

```sh
# Browse server mods in the interactive TUI
mcpm mods list -s ./server

# List all disabled mods in Console mode including the status column
mcpm mods list -s ./server --console -C INMVFSL -F "@status =disabled"

# Expand all declarations and print TSV with headers
mcpm mods list -s ./server --tsv -H -E

# Output JSON array and extract all mod IDs
mcpm mods list -s ./server --json | jq '.[].modid'

# List mods on a remote server over SSH
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft --console -p 4
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Default on an interactive terminal, `--tui` | Scrollable mod tree and Details card with live filtering and background remote source identification |
| `console` | `--console` (or non-interactive fallback) | Width-adaptive table on a terminal; indented key-value blocks when stdout is redirected |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 6 default columns (7 with `status`), supporting `-H` and column selection |
| `json` | `--json` / `--format json` | JSON array containing all 12 fields per item |

### Output format

#### TUI

Displays the mod tree, Details card, and optional Filter card. See [`mcpm-tools mods list`](../../mods/list.md#tui) for the full keybinding table.

#### Console

```text
[1-fabric]  Sodium        sodium      0.6.0    mods/sodium.jar          [Fabric]
[2-fabric]  Fabric API    fabric-api  0.105.0  mods/fabric-api.jar      [Fabric] (+42 mods)
[3-fabric]  Iris Shaders  iris        1.8.0    mods/iris.jar.disabled   [Fabric]
```

When stdout is redirected with explicit `--console` and without `--width`, records are printed as indented key-value blocks.

#### TSV

Outputs 6 columns by default (`index`, `name`, `modid`, `version`, `filename`, `loaders`); use `-C` / `--columns` / `--column` to include `status` (7 columns total):

```text
index	name	modid	version	filename	status	loaders
1-fabric	Sodium	sodium	0.6.0	mods/sodium.jar	enabled	fabric
```

| Letter | Column | Default | Description |
| --- | --- | --- | --- |
| `I` | `index` | Yes | Canonical index |
| `N` | `name` | Yes | Mod display name or filename stem |
| `M` | `modid` | Yes | Mod ID; empty string if unrecognized or failed |
| `V` | `version` | Yes | Mod version; empty string if unrecognized or failed |
| `F` | `filename` | Yes | Archive path formatted per `--path-style` |
| `S` | `status` | No | `enabled` (`.jar`) or `disabled` (`.jar.disabled`) |
| `L` | `loaders` | Yes | Comma-separated recognized loader IDs |

#### JSON

Schema:

```ts
type ServerModsListOutput = ListItem[];

type ListItem = {
  index: string;
  name: string;
  modid: string | null;
  version: string | null;
  path: string;
  filename: string;
  source: string[];
  status: "enabled" | "disabled";
  loaders: string[];
  failed_loaders: string[];
  extra_declarations: number;
  error: string | null;
};
```

Example:

```json
[
  {
    "index": "1-fabric",
    "name": "Sodium",
    "modid": "sodium",
    "version": "0.6.0",
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "source": [],
    "status": "enabled",
    "loaders": ["fabric"],
    "failed_loaders": [],
    "extra_declarations": 0,
    "error": null
  }
]
```

### Notes

- **Server loader scope**: Identifies mods exclusively with the registered server's declared loader (`--loader` / `--loaders` overrides are not provided). Files unrecognized by that loader without parse errors are counted as filtered out.
- **Selection and filter order**: Input selectors (`[INPUT]...`, `--file`, `--modid`, `--name`) choose which files participate first, and `-F` / `--filter` filters declarations within those files.
