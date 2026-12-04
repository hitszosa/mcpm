# `mcpm-tools mods list`

Browse or list Minecraft mod declarations, versions, enabled status, and loaders from files and directories. Supports interactive TUI, styled Console tables, and clean script-friendly Raw TSV output.

[简体中文](../../docs-zh/mods/list.md)

## Command form

```text
mcpm-tools mods list [OPTIONS] [PATH]...
```

## Arguments and options

### Arguments

| Argument | Description |
| --- | --- |
| `[PATH]...` | Mod files (`.jar` / `.jar.disabled`) or directories; redirected stdin appends one path per line. Defaults to `.` when omitted. |

### Mode and loading options

| Option | Description |
| --- | --- |
| `-N`, `--no-ui` | Disable the TUI and print a formatted Console list. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent outer-archive reads and metadata parses (default: `10`); use `1` for sequential processing. |
| `-P`, `--identify-parallelism <COUNT>` | TUI only: maximum concurrent remote source identification requests (default: `10`). |
| `--source <SOURCE>` / `--sources <SOURCES>` | TUI only: select remote sources for background identification (such as `modrinth`, `curseforge`); explicit choices replace defaults. |
| `--no-cache` | Disable read-only cache lookups and parse files directly. |
| `--cache-dir <PATH>` | Use an initialized cache directory instead of `~/.mcpm/cache/mods`; conflicts with `--no-cache`. |

### Filter and style options

| Option | Description |
| --- | --- |
| `-F`, `--filter <FILTER>` | Filter displayed rows and initialize the TUI Filter card; see [Filter syntax](filter.md). |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict identification to specific loaders (`forge`, `neoforge`, `fabric`). |
| `-E`, `--expanded` | Expand all branches in TUI; list every declaration and nested mod in Console and Raw (Console also lists loader-filtered filenames). |
| `--index-type <TYPE>` | Index layout in Console and TUI: `flat` (default, full indices) or `tree` (aligned first item with nested indentation). Ignored in Raw mode. |
| `-C <INMVFSL>` | Select columns by letter: `I`=index, `N`=name, `M`=modid, `V`=version, `F`=filename, `S`=status, `L`=loaders. |
| `--columns <COLUMNS>` | Comma-separated column names, combined with `-C` and `--column`. |
| `--column <COLUMN>` | Select one column; repeatable. |
| `-H`, `--headers` | Print the column header row in Raw TSV mode; ignored by Console and TUI. |
| `--path-style <STYLE>` | Format nested archive paths: `full` (default), `inner`, or `outer`. |
| `--width <WIDTH>` | Override Console layout width (`1`–`65535`); ignored by TUI and Raw. |

## Examples

```sh
# Open the interactive TUI for the current directory
mcpm-tools mods list

# Print a Console table including enabled/disabled status
mcpm-tools mods list ./mods -N -C INMVFSL

# List all disabled Fabric mods in expanded Raw TSV with headers
mcpm-tools mods list ./mods --raw -H -E -F "@status =disabled & @loaders =fabric"

# List mods on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods list /srv/minecraft/mods -N -p 4
```

## Columns

Six columns are shown by default: `index`, `name`, `modid`, `version`, `filename`, and `loaders`. Select `status` or custom subsets with `-C`, `--columns`, or `--column`. Selected columns always appear in the canonical order `I, N, M, V, F, S, L`.

| Letter | Name (Raw header) | Content |
| --- | --- | --- |
| `I` | `index` | Hierarchical index identifying file, loader, declaration, and nesting position. |
| `N` | `name` | Mod display name; falls back to the filename stem for unrecognized files. |
| `M` | `modid` | Mod identifier; empty for unrecognized or failed rows. |
| `V` | `version` | Mod version string; empty for unrecognized or failed rows. |
| `F` | `filename` | Outer filename or nested archive chain formatted by `--path-style`. |
| `S` | `status` | Enabled status: `enabled` (`.jar`) or `disabled` (`.jar.disabled`); nested rows inherit their outer archive's status. |
| `L` | `loaders` | Recognized loader information. |

## Output modes

### TUI mode (default in a terminal)

Displays a scrollable mod tree above a compact Details card. Background source identification runs in list order for outer archives, and pressing `Enter` on a matched source field opens that project's published files.

- **Navigation and tree**: `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End` move selection; `Left`/`Right` or `Space` expands or collapses one level; `e` expands all.
- **Filter and details**: `F` opens or focuses the Filter card (`Esc` or uppercase `Q` closes while keeping the filter, `r` clears it); `Tab`/`Shift-Tab` switches cards; `c` copies the full selected Details field; `Enter` opens matched source release files or toggles full Details; `i` views skipped files; `q`/`Esc` quits.

### Console mode (`-N` / `--no-ui`)

Adapts between aligned columns and stacked field groups according to terminal width without performing remote source lookups. The compact view shows the first recognized declaration per file with counts of additional declarations; `-E` / `--expanded` lists every declaration and loader failure. Appends skipped-file and read-only cache hit summaries at the end.

### Raw mode (`--raw` or redirected stdout)

Writes clean, unstyled TSV with tabs, newlines, and backslashes escaped:

- **No visual decorations**: Tree indentation spaces and guide symbols from `--index-type tree` are never emitted; `index` is always the canonical index string (such as `1` or `1-fabric+1`).
- **Clean cell values**: `loaders` emits lowercase comma-separated loader IDs (such as `fabric` or `forge,neoforge`) and is empty for unrecognized or failed rows—never `[Fabric]`, `(+2 mods)`, or `[unrecognized]`. `status` is strictly `enabled` or `disabled`.
- **Headers and summaries**: Omitted by default; pass `-H` / `--headers` to emit the lowercase header row. Skipped-file and cache summaries are never written in Raw mode.

## Directory scanning and errors

- Directories are scanned non-recursively for `.jar` and `.jar.disabled` files sorted by path; symbolic links to files and directories are followed.
- Invalid paths or loader parsing failures report errors to stderr while remaining inputs continue; any failure causes a non-zero exit status.

## Shared behavior

See [Mod commands](README.md#shared-behavior) for loader selection, path styles, caching, and SSH execution.
