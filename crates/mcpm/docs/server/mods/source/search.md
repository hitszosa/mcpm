# Search remote projects for a server (`mcpm mods source search`)

Search mod projects on Modrinth, CurseForge, and other configured remote platforms using a registered server's Minecraft version and loader as default compatibility filters. For standalone usage, see [`mcpm-tools mods source search`](../../../mods/source/search.md); for the full expression reference, see [Search expression syntax](../../../mods/source/README.md#search-expression-syntax).

[简体中文](../../../../docs-zh/server/mods/source/search.md)

---

## `mcpm mods source search`

Automatically apply the server's Minecraft version and loader and search all selected remote sources concurrently for compatible projects.

```text
mcpm mods source search [OPTIONS] [QUERY]
```

### Options

| Option | Description |
| --- | --- |
| `[QUERY]` | Search expression (keywords first, optional `@version` / `@loader` after); omit to browse under active filters |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults; preserves explicit `-g`, `-l`, and expression fields |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list (`modrinth`, `curseforge`, `curseforge@KEY`) replacing defaults |
| `-g`, `--game-version <GAME_VERSION>` | Override the server's default Minecraft version filter |
| `-l`, `--loader <LOADER>` | Override the server's default loader filter |
| `--sort <SORT>` | Sort order: `default`, `downloads`, `updated`, `newest` (Modrinth only); defaults to `search_sort` in `sources.toml` |
| `--offset <OFFSET>` | Number of projects to skip; defaults to `0` |
| `--limit <LIMIT>` | Results per page (`1`–`100`; CurseForge caps at `50`); defaults to `page_limit` in `sources.toml` |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <IONSPDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | Select output columns (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`); selecting columns switches terminal default to `console` |

See [README](../../../README.md) for global options.

### Examples

```sh
# Search for "create" in the interactive TUI using server version and loader defaults
mcpm mods source search create -s ./my-server

# Search CurseForge only in Console mode
mcpm mods source search "Steam 'n' Rails" --source curseforge --console

# Disable default server version and loader filters
mcpm mods source search create --all-versions

# Override version and output selected TSV columns
mcpm mods source search create -g 1.21.1 --tsv -H --columns source,name,id

# Output a JSON report
mcpm mods source search create --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Default on an interactive terminal (when no columns are selected), `--tui` | Multi-source tabbed browser with expression completion and release file drill-down |
| `console` | `--console`, terminal default when columns are selected, or non-interactive fallback | Width-adaptive table on a terminal; indented record blocks or selected columns when redirected |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | All 7 columns by default, supporting `-H` and column selection |
| `json` | `--json` / `--format json` | Single JSON object containing pagination metadata, `sources`, and `items` |

### Output format

#### TUI

See [`mcpm-tools mods source search`](../../../mods/source/search.md#tui) for layout and keybindings (`[` / `]` switch sources, `/` edits the expression, `Enter` opens release files).

#### Console

```text
Modrinth · 1–1 / 123
1  Create  create  LNytGWDc  Aesthetic Technology
```

#### TSV

Outputs all 7 columns by default (`index`, `source`, `name`, `slug`, `id`, `summary`, `url`):

```text
index	source	name	slug	id	summary	url
1	modrinth	Create	create	LNytGWDc	Aesthetic Technology	https://modrinth.com/mod/create
```

| Letter | Column | Description |
| --- | --- | --- |
| `I` | `index` | 1-based rank within the platform page |
| `O` | `source` | Source ID |
| `N` | `name` | Project display name |
| `S` | `slug` | Project slug; empty string if absent |
| `P` | `id` | Platform project ID |
| `D` | `summary` | Short project summary |
| `U` | `url` | Project page URL; empty string if absent |

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../../../mods/cache.md#json)):

```ts
type ServerSourceSearchOutput = {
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

- **Filter precedence**: Expression fields (`@version` / `@loader`) > CLI `-g` / `-l` > server defaults. Use `@version *` or `@loader *` in the expression to clear an individual default filter.
- **Partial source failures**: If some sources fail, results from succeeding sources are still shown and non-interactive runs exit with code `1`. JSON records failure details in `sources[].error`.
