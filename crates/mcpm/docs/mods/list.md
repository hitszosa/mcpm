# Mod list (`mcpm-tools mods list`)

Interactively browse or list Minecraft mod declarations, versions, enabled status, and loader metadata across specified files and directories. To browse a registered server's `mods/` directory using its configured loader, see [`mcpm mods list`](../server/mods/list.md).

[简体中文](../../docs-zh/mods/list.md)

---

## `mcpm-tools mods list`

Scan `.jar` and `.jar.disabled` files in the given paths and display the mod list with interactive TUI browsing, background remote source identification, and expression filtering.

```text
mcpm-tools mods list [OPTIONS] [PATH]...
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]...` | Mod files (`.jar` / `.jar.disabled`) or directories, freely mixed; redirected stdin appends one path per line; defaults to `.` |
| `-F`, `--filter <FILTER>` | Filter displayed rows by expression and prefill the TUI Filter card; see [Filter syntax](filter.md) |
| `-l`, `--loader <LOADER>` | Restrict loaders used for identification (`forge`, `neoforge`, `fabric`); comma-separated or repeatable |
| `-L`, `--loaders <LOADERS>` | Comma-separated loader list merged with `--loader` |
| `-E`, `--expanded` | Expand all branches by default in TUI; list every declaration and nested mod in Console, TSV, and JSON |
| `--index-type <TYPE>` | Numbering layout in Console and TUI: `flat` (default, full index) or `tree` (aligned root with indented nested levels) |
| `--path-style <STYLE>` | Nested archive path format: `full` (default), `inner`, or `outer` |
| `--width <WIDTH>` | Explicit Console layout width (`1`–`65535`) |
| `-p`, `--parallelism <COUNT>` | Maximum outer archives read and identified concurrently; defaults to `10` |
| `-P`, `--identify-parallelism <COUNT>` | TUI only: maximum concurrent remote identification requests for outer archives; defaults to `10` |
| `--source <SOURCE>` / `--sources <SOURCES>` | TUI only: remote sources used for background identification (for example `modrinth`, `curseforge`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | TUI only: override mirror routing order and timeouts on the execution host |
| `--no-cache` | Skip read-only cache lookups and parse files directly |
| `--cache-dir <PATH>` | Use an initialized custom cache directory; mutually exclusive with `--no-cache` |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <INMVFSL>` | Single-letter column selection: `I`=index, `N`=name, `M`=modid, `V`=version, `F`=filename, `S`=status, `L`=loaders |
| `--columns <COLUMNS>` | Comma-separated column names merged with `-C` and `--column` |
| `--column <COLUMN>` | Select a single column; repeatable |

See [README](../README.md) for global options.

### Examples

```sh
# Open the interactive TUI for the current directory
mcpm-tools mods list

# List a directory in Console mode including the enabled/disabled status column
mcpm-tools mods list ./mods --console -C INMVFSL

# Expand all declarations, filter disabled Fabric mods, and print TSV with headers
mcpm-tools mods list ./mods --tsv -H -E -F "@status =disabled & @loaders =fabric"

# Output a JSON array and extract enabled mod IDs and versions with jq
mcpm-tools mods list ./mods --json | jq '.[] | select(.status == "enabled") | {modid, version}'

# List mods on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods list /srv/minecraft/mods --console -p 4
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Default on an interactive terminal, `--tui` | Scrollable mod tree and Details card with live filtering and background remote source identification |
| `console` | `--console` (or automatic fallback when stderr is redirected or `TERM=dumb`) | Width-adaptive table on a terminal; indented key-value blocks when stdout is redirected |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | Tab-separated table supporting `-H` and `-C` / `--columns` / `--column` |
| `json` | `--json` / `--format json` | JSON array containing all 12 fields per item |

### Output format

#### TUI

Displays a scrollable mod tree above a Details card (including background remote source identification results) and a Filter card when filtering is open.

| Key | Action |
| --- | --- |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | Move selection or scroll details |
| `←` / `→` / `Space` | Expand or collapse the current level |
| `e` | Expand all levels |
| `f` / `F` | Open or focus the Filter card (`Esc` / `Q` closes it while keeping the filter) |
| `r` | Reset the active filter |
| `Tab` / `Shift+Tab` | Move focus between cards |
| `c` | Copy the selected field value from Details |
| `Enter` | Open release files for a matched source field, or toggle full-screen details on other fields |
| `i` | View files skipped by loader filtering |
| `q` / `Esc` | Exit TUI |

#### Console

On a terminal, each file shows its first recognized declaration and the count of remaining declarations by default, followed by loader filter counts and a cache hit summary:

```text
[1-fabric]  Sodium        sodium      0.6.0    mods/sodium.jar          [Fabric]
[2-fabric]  Fabric API    fabric-api  0.105.0  mods/fabric-api.jar      [Fabric] (+42 mods)
[3-fabric]  Iris Shaders  iris        1.8.0    mods/iris.jar.disabled   [Fabric]
```

When stdout is redirected with explicit `--console` and without `--width`, records are printed as single-column indented key-value blocks:

```text
[1-fabric]
  name: Sodium
  modid: sodium
  version: 0.6.0
  filename: mods/sodium.jar
  loaders: [Fabric]
```

Passing `--width <WIDTH>` renders a table formatted to that width.

#### TSV

Outputs 6 columns by default (`index`, `name`, `modid`, `version`, `filename`, `loaders`). Use `-C` / `--columns` / `--column` to include `status` (7 columns total) or select any subset; columns always appear in canonical order (`index`, `name`, `modid`, `version`, `filename`, `status`, `loaders`):

```text
index	name	modid	version	filename	status	loaders
1-fabric	Sodium	sodium	0.6.0	mods/sodium.jar	enabled	fabric
2-fabric	Fabric API	fabric-api	0.105.0	mods/fabric-api.jar	enabled	fabric
3-fabric	Iris Shaders	iris	1.8.0	mods/iris.jar.disabled	disabled	fabric
```

| Letter | Column | Default | Description |
| --- | --- | --- | --- |
| `I` | `index` | Yes | Canonical index (for example `1-fabric`, `1-fabric+1`) |
| `N` | `name` | Yes | Mod display name, or filename stem for unrecognized files |
| `M` | `modid` | Yes | Mod ID; empty string if unrecognized or failed |
| `V` | `version` | Yes | Mod version; empty string if unrecognized or failed |
| `F` | `filename` | Yes | Outer file path or nested archive chain formatted per `--path-style` |
| `S` | `status` | No | Enabled state: `enabled` (`.jar`) or `disabled` (`.jar.disabled`) |
| `L` | `loaders` | Yes | Comma-separated lowercase recognized loader IDs; empty string if unrecognized or failed |

#### JSON

Schema:

```ts
type ListOutput = ListItem[];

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

- **Directory scan scope**: Directories are enumerated non-recursively for direct `.jar` and `.jar.disabled` entries sorted by path, following symbolic links to regular files and directories.
- **JSON option interaction**: JSON respects `-E` / `--expanded` and `-F` / `--filter`, always emits all 12 fields, and ignores column selection, `-H`, `--index-type`, `--path-style`, `--width`, and TUI remote identification flags.
- **Partial failures**: If an individual path is invalid or fails to parse, processing continues for the remaining inputs and the command exits with code `1`. Console and TSV write per-item diagnostics to `stderr`; JSON folds diagnostics into a single-line JSON error object on `stderr`.
