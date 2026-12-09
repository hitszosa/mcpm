> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# Debug palette

Displays the 8 ordinary ANSI colors, 8 bright ANSI colors, and default foreground (17 colors total) in Normal, Bold, and Dim styles, along with the active Console and TUI theme semantic role mappings. Colors use the terminal's palette and default background, so the command can help compare light and dark terminal themes. Runs locally only (`--ssh` exits with status `1`).

```sh
mcpm-tools debug palette
mcpm-tools debug palette --console
mcpm-tools debug palette --console > palette.txt
mcpm-tools debug palette --json
```

## Output modes

- **Supported modes**: `tui`, `console`, `json` (**no `tsv`**).
- **Defaults**: `tui` on an interactive terminal (automatically falling back to `console` when `stderr` is not a TTY or `TERM=dumb`); `console` when `stdout` is redirected (non-TTY; not overridden by `cli.toml` `[output] non_tty_format`).
- **Hard gates**: explicitly requesting `--tsv` (via CLI or `MCPM_FORMAT`) exits immediately with status `2`. Explicitly requesting `--tui` when `stdout`/`stderr` is not a TTY or `TERM=dumb` also exits with status `2`.
- **TUI**: interactive scrollable preview showing `crossterm` names (`Color::DarkGreen`, `Color::Green`, `Color::Reset`) with `Attribute::Bold` and `Attribute::Dim` columns (vertical layout on narrow terminals). Scroll with `Up`/`Down`, `j`/`k`, `PageUp`/`PageDown`, `Home`/`End`; exit with `q`, `Esc`, or `Ctrl+C`.
- **Console**:
  - **`Interactive` (TTY)**: prints `owo-colors` expressions (`.green()`, `.green().bold()`, `.green().dimmed()`, `.default_color()`) with matching samples plus `Active Theme Roles` for the active Console and TUI schemes (`NO_COLOR` disables ANSI styling).
  - **`Plain` (non-TTY)**: emits an ANSI-free diagnostic listing with `color_status`, `styles`, all 17 `colors` entries (`console`, `owo`, `tui`, `progress`), and `active_theme` (`console_scheme` and `tui_scheme` role mappings).
- **JSON** (`--json`): top-level JSON **Object**:
  - `no_color` (`boolean`), `stdout_color_enabled` (`boolean`), `stderr_color_enabled` (`boolean`), `terminal_light_background` (`boolean | null`, always `null` under `--json` because OSC background probing is disabled)
  - `styles` (`string[]`): `["normal", "bold", "dim"]`
  - `colors` (`array` of 17 objects in ANSI index order `0..=16`): `index`, `console_name`, `owo_method`, `tui_name`, `progress_name` (`string | null`, `null` for index 16 default foreground), `bright` (`boolean`), `is_default` (`boolean`)
  - `active_theme` (`object`): `console_scheme`, `tui_scheme`, `console_roles` (`primary`, `secondary`, `important`, `normal`, `muted`, `warning`, `success`, `danger`), and `tui_roles` (same 8 roles plus `selection_bg: string | null`).

```json
{"no_color":false,"stdout_color_enabled":false,"stderr_color_enabled":false,"terminal_light_background":null,"styles":["normal","bold","dim"],"colors":[{"index":0,"console_name":"black","owo_method":".black()","tui_name":"Black","progress_name":"black","bright":false,"is_default":false}],"active_theme":{"console_scheme":"default_dark","tui_scheme":"default_dark","console_roles":{"primary":"Cyan","secondary":"Blue","important":"Grey","normal":"Grey","muted":"Grey","warning":"Yellow","success":"Green","danger":"Red"},"tui_roles":{"primary":"Cyan","secondary":"Blue","important":"Grey","normal":"Grey","muted":"Grey","warning":"Yellow","success":"Green","danger":"Red","selection_bg":"#303030"}}}
```

`NO_COLOR` disables colors. Default foreground is `Color::Reset` in TUI and `.default_color()` in Console rather than fixed white. See [README](../../README.md) for global output options and exit codes.
