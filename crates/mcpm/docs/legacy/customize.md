> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# Customize colors

`mcpm-tools customize` opens the TUI by default and also supports `console`, `tsv`, and `json` modes for querying and updating theme settings. Configuration lives in `~/.mcpm/frontend/theme`; missing values use embedded defaults.

The top level directly lists TUI Dark, TUI Light, Console Dark, and Console Light, each selecting its own palette. The terminal background is detected automatically; rendering uses the matching palette, falling back to dark when detection is unavailable. Left/Right previews; Enter applies and saves. Press `n` to enter an immutable ID and copy the selected category's current scheme. Name initially matches ID. Press `r` to change only Name, `d` and type `DELETE` to delete, or `e` to open Editing ID with Name, Types checkboxes, Primary, and Secondary. Select Name to edit it inline; Left/Right, Home/End, Backspace and Delete move or edit the text. Shortcut letters are text while Name is selected; Ctrl-C requests exit. Space toggles Types; Enter saves from every row. Types filters previews to TUI, Console, or both. Colors display TUI names in their actual colors. Bundled schemes cannot be deleted. Up/Down selects a field; Esc reverts drafts or cancels input; `q` / `Ctrl-C` requests exit. Unsaved changes show a status-bar confirmation: `Y` saves and quits, `N` discards and quits, `Esc` keeps editing. The status bar shows saved file paths in green, warnings in yellow, and errors in red (unless `NO_COLOR` is set).

All settings display English names, also accepted by `get`/`set` (case-insensitive). Existing property paths remain accepted.

```sh
mcpm-tools customize
mcpm-tools customize --console
mcpm-tools customize list --tsv -H
mcpm-tools customize list --tsv -H --columns key,value,label,display
mcpm-tools customize list --json
mcpm-tools customize --theme tui-dark scheme list --tsv -H
mcpm-tools customize --theme tui-dark scheme list --tsv -H --columns id,name,active,bundled,types,primary,secondary
mcpm-tools customize --theme tui-dark scheme create ocean --name Ocean --json
mcpm-tools customize --theme tui-dark scheme use ocean
mcpm-tools customize scheme rename ocean "Ocean Blue"
mcpm-tools customize scheme delete ocean
mcpm-tools customize set "TUI Dark Primary Color" Cyan
mcpm-tools customize get "Console Dark Primary Color" --json
```

## Previews and style files

Upper-left and upper-right panels show TUI Dark and Light example cards. Lower-left and lower-right simulate Console Dark and Light output. Narrow terminals stack panels; short terminals show the available portion with a height prompt. Previews preserve the terminal background and show a switch-mode hint only for a mismatched or unknown terminal mode. Console samples have a dim border and a blank line above them. There is no appearance setting.

Startup scans every `.toml` collection in `CONFIG_DIR/styles`. Each contains a `[[style]]` array. Invalid files or individual styles produce warning logs and are skipped without blocking other styles. Unavailable selections fall back to bundled defaults. `--log-level off` suppresses stderr warnings; file logs still record them. Files load in sorted order; later duplicate IDs in ordinary collections are skipped; `custom.toml` overrides take precedence.

```toml
[[style]]
version = 1
id = "ocean"
name = "Ocean"
types = ["tui"]
primary = "Cyan"
secondary = "Blue"
```

Style entries override bundled defaults by ID, including partial overrides. All panel-created and panel-edited schemes are saved to `styles/custom.toml`, loaded last to override matching IDs. Other collections remain untouched. Deleting an imported scheme records its ID in the top-level `deleted` array in `styles/custom.toml`, so it stays hidden after restart. Recreating the ID clears that record. Selections live in `settings.toml`, loader and proxy colors in `loader_colors.toml` (which defines `[loader_colors.console]` and `[loader_colors.tui]` entries for mod loaders, plugin cores, and `velocity`, defaulting to `cyan` in Console and `Cyan` in TUI). Writes replace individual files atomically; reserialization removes comments and original formatting from edited files.

Console names: `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, their `bright_` variants, and `default_color`. TUI names: `Black`, `DarkRed`, `DarkGreen`, `DarkYellow`, `DarkBlue`, `DarkMagenta`, `DarkCyan`, `Grey`, `DarkGrey`, `Red`, `Green`, `Yellow`, `Blue`, `Magenta`, `Cyan`, `White`, `Reset`. An uppercase initial selects exact TUI names; a lowercase initial selects exact Console names. `Red` and `red` therefore have different brightness. Settings always display TUI names. Use `mcpm-tools debug palette` to inspect terminal colors.

IDs allow ASCII letters, digits, underscores and hyphens. They must be unique and cannot be edited after creation. Name is an editable display label. Use `scheme create ID --name NAME` to set both at creation.

## Output modes

See [README](../README.md) for global `Output options` and the mode priority chain. Requesting an unsupported format (such as `--tui` on any subcommand, `--tui` without an interactive terminal / under `TERM=dumb`, or `--tsv` on `get`, `set`, or `scheme use|create|rename|delete`) exits immediately with status `2`.

| Command | Supported modes | Terminal default (TTY) | Redirected default (non-TTY) | Affected by `cli.toml` `non_tty_format` | JSON top-level shape |
| --- | --- | --- | --- | --- | --- |
| `customize` (no subcommand) | `tui`, `console`, `tsv`, `json` | `tui` | `tsv` | Yes | Array |
| `customize list` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Array |
| `customize scheme list` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Array |
| `customize get` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `customize set` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `customize scheme use\|create\|rename\|delete` | `console`, `json` | `console` | `console` (Plain) | No | Object |

### TUI and Console

- **TUI** (bare `customize` only): interactive palette editor and live previews on `stderr`; `NO_COLOR` disables styling while allowing edits. Automatically degrades to `console` (equivalent to `customize list`) when `stderr` is not a TTY or `TERM=dumb` (explicit `--tui` fails with exit status `2` instead of degrading).
- **Console** (`Interactive` on TTY vs `Plain` ANSI-free on non-TTY):
  - `customize` / `customize list`: `Interactive` groups settings under `Themes`, `Active Scheme Colors`, and `Loader Colors` with colored values; `Plain` emits `<key> = <value>` (appending `(<display>)` when `display != value`).
  - `customize get`: `Interactive` prints `<label> (<key>) = <display>` (with `[<value>]` when distinct); `Plain` prints a four-line `key` / `label` / `value` / `display` block.
  - `customize set`: `Interactive` prints a single-line confirmation (`Updated ...: <prev> -> <new>` or `Set ... = <new>`); `Plain` prints `updated <key>: <prev> -> <new>` or `set <key> = <new>`.
  - `customize scheme list`: `Interactive` marks the active scheme with `*` and shows color previews, `[bundled]`/`[custom]`, and `types`; `Plain` prints `* <id>  <name>  bundled=<bool>  types=<types>  primary=<color>  secondary=<color>`.
  - `customize scheme use|create|rename|delete`: prints a single-line action confirmation (does not dump the full scheme list).

### TSV

Only bare `customize`, `customize list`, and `customize scheme list` support TSV and expose `-H`/`--headers`, `--columns`, and `--column` under `Output options`. Passing `-H`/`--headers` writes a header row first. Fields escape `\`, `\t`, `\n`, and `\r` so every record stays single-line with a fixed column count.

- **`customize` and `customize list`** (2 default / 4 available):
  - Default columns: `key`, `value`
  - All available columns (canonical order and `-H` header names): `key`, `value`, `label`, `display`
  - `value` is always the canonical persisted value accepted by `customize set` (scheme ID for `theme.*`, canonical color name for color settings); `display` is the human-readable display name.
- **`customize scheme list`** (3 default / 7 available):
  - Default columns: `id`, `name`, `active`
  - All available columns (canonical order and `-H` header names): `id`, `name`, `active`, `bundled`, `types`, `primary`, `secondary`
  - `active` and `bundled` are `true` / `false`; `types` is comma-separated (e.g. `tui,console`); `primary` and `secondary` are canonical TUI color names.

### JSON

- **`customize` (non-TUI) and `customize list`**: top-level JSON **Array** of setting objects. **`customize get`**: top-level JSON **Object** (same 4 fields, no `previous_value`). **`customize set`**: top-level JSON **Object** with an additional `previous_value` (`string | null`, `null` when creating a previously absent key):

| Field | Type | Description |
| --- | --- | --- |
| `key` | `string` | Persistent setting key (e.g. `theme.tui_dark`). |
| `label` | `string` | English display label (e.g. `TUI Dark`). |
| `value` | `string` | Canonical persisted value (e.g. `default_dark` or `Cyan`). |
| `display` | `string` | Human display name (e.g. `Default Dark` or `Cyan`). |
| `previous_value` | `string \| null` | (`set` only) Previous persisted value before the update, or `null` if previously unset. |

```json
{"key":"styles.default_dark.primary","label":"Console Dark Primary Color","value":"Cyan","display":"Cyan","previous_value":"Blue"}
```

- **`customize scheme list`**: top-level JSON **Array** of scheme objects (`selection_bg` is `null` when unset):

| Field | Type | Description |
| --- | --- | --- |
| `id` | `string` | Scheme identifier. |
| `name` | `string` | Scheme display name. |
| `theme` | `string` | Queried theme slot (`console-dark`, `console-light`, `tui-dark`, or `tui-light`). |
| `active` | `boolean` | Whether this scheme is active for the queried slot. |
| `bundled` | `boolean` | Whether this scheme is bundled. |
| `types` | `string[]` | Applicable targets (`tui`, `console`). |
| `primary` | `string` | Canonical TUI primary color name. |
| `secondary` | `string` | Canonical TUI secondary color name. |
| `selection_bg` | `string \| null` | Hex background color (e.g. `"#303030"`) or `null`. |

```json
[{"id":"default_dark","name":"Default Dark","theme":"console-dark","active":true,"bundled":true,"types":["tui","console"],"primary":"Cyan","secondary":"Blue","selection_bg":"#303030"}]
```

- **`customize scheme use | create | rename | delete`**: top-level JSON **Object** tagged by `action` (no full `schemes` array):
  - `use`: `action` (`"use"`), `theme`, `key`, `id`, `name`, `previous_id`
  - `create`: `action` (`"create"`), `theme`, `key`, `id`, `name`, `cloned_from`, `active` (`boolean`), `types` (`string[]`), `primary`, `secondary`
  - `rename`: `action` (`"rename"`), `id`, `name`, `previous_name`
  - `delete`: `action` (`"delete"`), `id`, `name`, `reset_themes` (`string[]`, `[]` if no slot fell back to default)

```json
{"action":"use","theme":"console-dark","key":"theme.console_dark","id":"ocean","name":"Ocean","previous_id":"default_dark"}
```
