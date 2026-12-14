# Search remote projects (`mcpm-tools mods source search`)

Search Minecraft mod projects on Modrinth, CurseForge, and other configured remote platforms using keywords and compatibility expressions. To apply a registered server's Minecraft version and loader automatically, see [`mcpm mods source search`](../../server/mods/source/search.md).

[简体中文](../../../docs-zh/mods/source/search.md)

---

## `mcpm-tools mods source search`

Query all selected remote sources concurrently and display platform results with interactive TUI browsing, search expression auto-completion, and direct drill-down into release files.

```text
mcpm-tools mods source search [OPTIONS] [QUERY]
```

### Options

| Option | Description |
| --- | --- |
| `[QUERY]` | Search expression with keywords first and optional `@version` / `@loader` fields after; see [Search expression syntax](README.md#search-expression-syntax); omit to browse under active filters |
| `--source <SOURCE>` | Select a source (`modrinth`, `curseforge`, `curseforge@KEY`); repeatable or comma-separated; replaces defaults |
| `--sources <SOURCES>` | Comma-separated source list merged with `--source`, replacing defaults |
| `-g`, `--game-version <GAME_VERSION>` | Filter projects by Minecraft version |
| `-l`, `--loader <LOADER>` | Filter projects by loader (for example `forge`, `neoforge`, `fabric`, `quilt`) |
| `--sort <SORT>` | Sort order: `default`, `downloads`, `updated`, `newest` (Modrinth only); defaults to `search_sort` in `sources.toml` (`downloads`) |
| `--offset <OFFSET>` | Number of projects to skip; defaults to `0` |
| `--limit <LIMIT>` | Results per page (`1`–`100`; CurseForge caps at `50`); defaults to `page_limit` in `sources.toml` (`20`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <IONSPDU>` | Single-letter column selection: `I`=index, `O`=source, `N`=name, `S`=slug, `P`=id, `D`=summary, `U`=url; selecting columns switches terminal default to `console` |
| `--columns <COLUMNS>` | Comma-separated column names (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`) merged with `-C` and `--column` |
| `--column <COLUMN>` | Select a single column name; repeatable |

See [README](../../README.md) for global options.

### Examples

```sh
# Search for "create" in the interactive TUI
mcpm-tools mods source search create

# Combine version and loader filters in a search expression
mcpm-tools mods source search 'create @version 1.20.1 @loader fabric'

# Match multiple versions and loaders on a specific source
mcpm-tools mods source search 'create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)' --source curseforge

# Select specific columns in Console table output
mcpm-tools mods source search create -g 1.21.1 -l fabric --console -C IONP

# Output TSV with headers
mcpm-tools mods source search create --tsv -H --limit 10

# Output a structured JSON report
mcpm-tools mods source search create --json --limit 10
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Default on an interactive terminal (when no columns are selected), `--tui` | Multi-source tabbed browser with live expression editing and release file drill-down |
| `console` | `--console`, terminal default when columns are selected, or non-interactive fallback | Width-adaptive per-source tables on a terminal; indented record blocks or selected columns when redirected |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | All 7 columns by default, supporting `-H` and column selection |
| `json` | `--json` / `--format json` | Single JSON object containing pagination metadata, per-source status, and `items` |

### Output format

#### TUI

Displays source tabs and a search expression input bar at the top, the results list in the middle, and a project details pane at the bottom.

| Key | Action |
| --- | --- |
| `[` / `]` / `1`–`9` | Switch between source tabs (each tab keeps its own pagination and selection) |
| `/` | Edit the search expression (`Enter` runs the search, `Esc` discards edits) |
| `↑` / `↓` / `PgUp` / `PgDn` | Move result selection or navigate candidates in the `@loader` / `@version` completion popup |
| `Tab` / `Shift+Tab` | Move focus across search input, results table, and details pane; confirm completion when popup is open |
| `Ctrl+R` | Retry loading a failed version catalog |
| `Enter` | Open release files for the selected project (`Esc` returns); expand or collapse fields in the details pane |
| `c` | Copy the selected field value from the details pane |
| `q` / `Esc` | Exit TUI |

#### Console

On a terminal, displays results per source in order (hiding the `source` column for a single source and showing source headers and page counts):

```text
Modrinth · 1–2 / 123
1  Create                 create   LNytGWDc  Aesthetic Technology
2  Create: Steam 'n' Rails  railways  ZzjhlDgM  Adding depth to Create's trains
```

When stdout is redirected with explicit `--console` (and no explicit column selection), outputs indented record blocks:

```text
Modrinth (1-1 / 123)
1. Create [modrinth / LNytGWDc] (slug: create)
  Summary: Aesthetic Technology
  URL: https://modrinth.com/mod/create
```

#### TSV

Outputs all 7 columns by default in order (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`):

```text
index	source	name	slug	id	summary	url
1	modrinth	Create	create	LNytGWDc	Aesthetic Technology	https://modrinth.com/mod/create
```

| Letter | Column | Description |
| --- | --- | --- |
| `I` | `index` | 1-based rank within the platform page (starting at `offset + 1`) |
| `O` | `source` | Source ID (for example `modrinth`, `curseforge`) |
| `N` | `name` | Project display name |
| `S` | `slug` | Project slug; empty string if absent |
| `P` | `id` | Platform project ID |
| `D` | `summary` | Short project summary |
| `U` | `url` | Project page URL; empty string if absent |

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../cache.md#json)):

```ts
type SourceSearchOutput = {
  query: string;
  offset: number;
  limit: number;
  sources: {
    source: string;
    offset: number;
    limit: number;
    count: number;
    total: number | null;
    error: ErrorObject | null;
  }[];
  items: {
    index: number;
    source: string;
    id: string;
    slug: string | null;
    name: string;
    summary: string;
    loaders: string[];
    game_versions: string[];
    categories: string[];
    url: string | null;
    icon_url: string | null;
  }[];
};
```

Example:

```json
{
  "query": "create",
  "offset": 0,
  "limit": 20,
  "sources": [
    {
      "source": "modrinth",
      "offset": 0,
      "limit": 20,
      "count": 1,
      "total": 123,
      "error": null
    }
  ],
  "items": [
    {
      "index": 1,
      "source": "modrinth",
      "id": "LNytGWDc",
      "slug": "create",
      "name": "Create",
      "summary": "Aesthetic Technology",
      "loaders": ["forge", "neoforge"],
      "game_versions": ["1.20.1"],
      "categories": ["technology"],
      "url": "https://modrinth.com/mod/create",
      "icon_url": null
    }
  ]
}
```

### Notes

- **Independent per-source ordering**: All selected sources are queried concurrently, preserving each platform's own ordering and pagination without cross-platform merging or deduplication.
- **Partial source failures**: If some sources fail, results from succeeding sources are still displayed and non-interactive runs exit with code `1`. JSON records failure details in `sources[].error`. TSV prints the header line only when at least one source succeeds.
