# Palette preview (`mcpm debug palette`)

[简体中文](../../docs-zh/debug/palette.md)

## `mcpm debug palette`

Preview the terminal's 8 standard colors, 8 bright colors, and default foreground color (17 entries in total) in Normal, Bold, and Dim styles, and report the active Console and TUI semantic theme role mappings to compare dark and light terminal color rendering.

```text
mcpm debug palette [OPTIONS]
```

### Options

This command has no command-specific options. It accepts global output options (`tui`, `console`, and `json`) and `--log-level`. See [Overview](../README.md) for global options.

### Examples

```sh
# Open the scrollable palette preview in an interactive terminal
mcpm debug palette

# Print styled color samples and active theme roles in Console mode
mcpm debug palette --console

# Export a plain-text color and theme diagnostic listing
mcpm debug palette --console > palette.txt

# Output structured color capabilities and theme mappings as JSON
mcpm debug palette --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Terminal default, `--tui` | Scrollable terminal palette preview (falls back to `console` when `stderr` is not a terminal or `TERM=dumb`) |
| `console` | Redirect default, `--console` | Prints styled color samples and theme roles in a terminal; prints color status, 17-color table, and active theme listing when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object containing color capabilities, the 17-color table, and active theme mappings |

### Output format

#### TUI

Displays a title and style column headers at the top, lists the 17 colors ordered by ANSI index `0..=16` with their `crossterm` names (such as `Color::DarkGreen`, `Color::Green`, `Color::Reset`) in `Normal`, `Bold (Attribute::Bold)`, and `Dim (Attribute::Dim)` styles in the body, and shows the visible row range and key hints at the bottom.

- Uses a three-column side-by-side layout when the terminal is at least 66 columns wide.
- Switches to a stacked row layout when the terminal is narrower than 66 columns, labeling `Color::<Name>`, `Color::<Name> + Attribute::Bold`, and `Color::<Name> + Attribute::Dim`.
- Displays a resize hint (`Enlarge terminal; q/Esc: quit`) when the terminal height is fewer than 5 rows.

```text
mcpm palette · crossterm · 16 colors + default foreground
Normal                 Bold (Attribute::Bold)  Dim (Attribute::Dim)
Color::Black           Color::Black            Color::Black
Color::DarkRed         Color::DarkRed          Color::DarkRed
Color::DarkGreen       Color::DarkGreen        Color::DarkGreen
...
Color::Reset           Color::Reset            Color::Reset
Rows 1-17 / 17 · colors follow terminal theme; NO_COLOR respected
q/Esc: quit · Up/Down: scroll · PgUp/PgDn · Home/End
```

| Key | Action |
| --- | --- |
| `↑` / `k` | Scroll up one row |
| `↓` / `j` | Scroll down one row |
| `PgUp` / `PgDn` | Page up / down |
| `Home` / `End` | Jump to top / bottom |
| `q` / `Esc` / `Ctrl+C` | Quit preview |

#### Console

In a terminal (with `--console`), prints the 17 `owo-colors` method names with styled samples, followed by the active Console and TUI theme role values:

```text
mcpm palette · owo-colors · Normal / Bold / Dim
8 ordinary colors + 8 bright colors + default foreground

  .black()
  .black().bold()
  .black().dimmed()

  .red()
  .red().bold()
  .red().dimmed()
...
  .default_color()
  .default_color().bold()
  .default_color().dimmed()

Active Theme Roles
  Console (default_dark): primary=Cyan secondary=Blue important=Grey normal=Grey muted=Grey warning=Yellow success=Green danger=Red
  TUI (default_dark): primary=Cyan secondary=Blue important=Grey normal=Grey muted=Grey warning=Yellow success=Green danger=Red selection_bg=#303030
```

When redirected (non-terminal), prints color status, styles, the 17-color index mapping, and active theme details:

```text
mcpm palette (plain)
color_status: no_color=false stdout_color=false stderr_color=false light_background=unknown
styles: normal, bold, dim

colors:
  [00] console=black          owo=.black()          tui=Black       progress=black
  [01] console=red            owo=.red()            tui=DarkRed     progress=red
  [02] console=green          owo=.green()          tui=DarkGreen   progress=green
...
  [16] console=default_color  owo=.default_color()  tui=Reset       progress=-

active_theme:
  console_scheme: default_dark (primary=Cyan, secondary=Blue, important=Grey, normal=Grey, muted=Grey, warning=Yellow, success=Green, danger=Red)
  tui_scheme: default_dark (primary=Cyan, secondary=Blue, important=Grey, normal=Grey, muted=Grey, warning=Yellow, success=Green, danger=Red, selection_bg=#303030)
```

#### JSON

Schema:

```ts
type PaletteOutput = {
  no_color: boolean;
  stdout_color_enabled: boolean;
  stderr_color_enabled: boolean;
  terminal_light_background: boolean | null; // null in JSON mode
  styles: ("normal" | "bold" | "dim")[];
  colors: {
    index: number; // 0..=16
    console_name: string;
    owo_method: string;
    tui_name: string;
    progress_name: string | null; // null for index 16 (default foreground)
    bright: boolean; // true for indices 8..=15
    is_default: boolean; // true for index 16
  }[];
  active_theme: {
    console_scheme: string;
    tui_scheme: string;
    console_roles: {
      primary: string;
      secondary: string;
      important: string;
      normal: string;
      muted: string;
      warning: string;
      success: string;
      danger: string;
    };
    tui_roles: {
      primary: string;
      secondary: string;
      important: string;
      normal: string;
      muted: string;
      warning: string;
      success: string;
      danger: string;
      selection_bg: string | null; // #RRGGBB or null
    };
  };
};
```

Example (`colors` contains all 17 entries for indices `0..=16`; the first and last entries are shown below):

```json
{
  "no_color": false,
  "stdout_color_enabled": false,
  "stderr_color_enabled": false,
  "terminal_light_background": null,
  "styles": [
    "normal",
    "bold",
    "dim"
  ],
  "colors": [
    {
      "index": 0,
      "console_name": "black",
      "owo_method": ".black()",
      "tui_name": "Black",
      "progress_name": "black",
      "bright": false,
      "is_default": false
    },
    {
      "index": 16,
      "console_name": "default_color",
      "owo_method": ".default_color()",
      "tui_name": "Reset",
      "progress_name": null,
      "bright": false,
      "is_default": true
    }
  ],
  "active_theme": {
    "console_scheme": "default_dark",
    "tui_scheme": "default_dark",
    "console_roles": {
      "primary": "Cyan",
      "secondary": "Blue",
      "important": "Grey",
      "normal": "Grey",
      "muted": "Grey",
      "warning": "Yellow",
      "success": "Green",
      "danger": "Red"
    },
    "tui_roles": {
      "primary": "Cyan",
      "secondary": "Blue",
      "important": "Grey",
      "normal": "Grey",
      "muted": "Grey",
      "warning": "Yellow",
      "success": "Green",
      "danger": "Red",
      "selection_bg": "#303030"
    }
  }
}
```

### Notes

- **Default foreground**: index `16` represents the terminal's default foreground color (`Color::Reset` in TUI, `.default_color()` in Console), which adapts to the terminal's own background theme.
- **`NO_COLOR` support**: when the `NO_COLOR` environment variable is set, both TUI and Console disable color styling and the `no_color` field is reported as `true`.
- **Terminal background detection**: in Console mode, `terminal_light_background` reports the detected terminal background (`true` for light, `false` for dark, `null` when unknown); in JSON mode, background probing is skipped and the value is `null`.
- **Local execution**: this command runs locally only; passing `--ssh` returns an error with exit code `1`.
