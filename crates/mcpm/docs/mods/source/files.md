# Browse release files (`mcpm-tools mods source files`)

List release files for remote mod projects by platform project ID or exact slug (alias `file`), with compatibility filtering, pagination, pinned file inspection, and dependency declarations. To apply a registered server's Minecraft version and loader automatically, see [`mcpm mods source files`](../../server/mods/source/files.md).

[简体中文](../../../docs-zh/mods/source/files.md)

---

## `mcpm-tools mods source files <PROJECT>`

Query release files for a single remote project, opening the interactive TUI file browser by default on a terminal, with `--selected` to pin a specific file to the top.

```text
mcpm-tools mods source files [OPTIONS] <[SOURCE:]PROJECT>
```

### Options

| Option | Description |
| --- | --- |
| `<[SOURCE:]PROJECT>` | Target project (platform project ID or exact slug); optional `<source>:` prefix pins the source |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing `sources.toml` defaults |
| `--selected <FILE_ID>` | Pin a specific file to the top regardless of current page or filters (single project only) |
| `-g`, `--game-version <GAME_VERSION>` | Filter release files by Minecraft version |
| `-l`, `--loader <LOADER>` | Filter release files by loader (alias `--loaders`); comma-separated or repeatable; matches if any loader matches |
| `--release-type <CHANNEL>` | Filter by release channel before pagination: `release`, `beta`, `alpha` |
| `--offset <OFFSET>` | Number of matching files to skip; defaults to `0` |
| `--limit <LIMIT>` | Maximum matching files returned (newest first); defaults to `page_limit` in `sources.toml` (`20`) |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `-C <ISOPFNVRGLABDU>` | Single-letter column selection (see TSV column table below); selecting columns switches terminal default to `console` |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select output columns (supports `game-versions` and `game_versions`); merged with `-C` |

See [README](../../README.md) for global options.

### Examples

```sh
# Browse Sodium release files in the interactive TUI
mcpm-tools mods source files sodium

# Pin a specific file ID and filter by game version and loader
mcpm-tools mods source files sodium --selected yaoBL9D9 -g 1.21.1 -l fabric

# Select file ID, filename, and dependency columns explicitly
mcpm-tools mods source files 688231 -l fabric -g 1.21.1 --columns id,filename,dependencies

# Output TSV with headers
mcpm-tools mods source files 688231 --tsv -H

# Output a JSON report
mcpm-tools mods source files sodium --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `tui` | Default on an interactive terminal (when no columns are selected), `--tui` | File list and details browser with pagination and field copying |
| `console` | `--console`, terminal default when columns are selected, or non-interactive fallback | Project heading, pagination counts, and file cards or selected columns |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | All 14 columns by default, supporting `-H` and column selection |
| `json` | `--json` / `--format json` | Single JSON object containing pagination metadata, `projects`, and `items` |

### Output format

#### TUI

Displays a file list and details pane; when `--selected` is passed, the pinned file stays visible in the top `Selected` region.

| Key | Action |
| --- | --- |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | Move file selection or scroll detail fields |
| `←` / `→` / `p` / `n` | Previous page / next page |
| `Tab` / `Shift+Tab` | Switch focus between file list and details pane |
| `Enter` | Expand or collapse full details |
| `c` | Copy the selected field value from the details pane |
| `q` / `Esc` | Exit TUI |

#### Console

Without explicit column selection, renders file cards:

```text
modrinth / AANobbMI
1 files shown · offset 0 · 42 matching files

1. Sodium 0.6.0
  ID: yaoBL9D9 · Version: mc1.21.1-0.6.0-fabric · release
  Minecraft: 1.21.1
  Loaders: fabric
  File: sodium-fabric-0.6.0+mc1.21.1.jar (123456 bytes, 1 dependencies)
  Dependencies: required:P7dR8mSH
  URL: https://cdn.modrinth.com/sodium.jar
```

#### TSV

Outputs all 14 columns by default in order (`index`, `selected`, `source`, `project`, `id`, `name`, `version`, `release`, `game_versions`, `loaders`, `filename`, `size`, `dependencies`, `url`):

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

| Letter | Column | Description |
| --- | --- | --- |
| `I` | `index` | 1-based rank on the page; empty string for a `--selected` pinned row |
| `S` | `selected` | Whether the row is the `--selected` pinned file (`true` / `false`) |
| `O` | `source` | Source ID |
| `P` | `project` | Platform project ID |
| `F` | `id` | Platform file ID |
| `N` | `name` | Release display name |
| `V` | `version` | Version string; empty string if absent |
| `R` | `release` | Release channel: `release` / `beta` / `alpha` / `unknown` |
| `G` | `game_versions` | Comma-separated supported Minecraft versions |
| `L` | `loaders` | Comma-separated supported loaders |
| `A` | `filename` | Release filename |
| `B` | `size` | File size in bytes |
| `D` | `dependencies` | Comma-separated `<kind>:<target>` entries (for example `required:P7dR8mSH`, `optional:gvQqBUqZ@file:file-9`) |
| `U` | `url` | Direct download URL; empty string if unavailable |

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../cache.md#json)):

```ts
type SourceFilesOutput = {
  offset: number;
  limit: number;
  projects: {
    input: string;
    source: string | null;
    project_id: string | null;
    offset: number;
    limit: number;
    count: number;
    total: number | null;
    error: ErrorObject | null;
  }[];
  items: {
    index: number | null;
    selected: boolean;
    source: string;
    project_id: string;
    file_id: string;
    name: string;
    version: string | null;
    release_type: "release" | "beta" | "alpha" | "unknown";
    game_versions: string[];
    loaders: string[];
    filename: string;
    size: number;
    download_url: string | null;
    hashes: {
      algorithm: "sha1" | "sha256" | "sha512" | "md5";
      value: string;
    }[];
    dependencies: {
      kind: "required" | "optional" | "incompatible" | "embedded" | "tool" | "include";
      target_type: "project" | "file" | "filename";
      source: string | null;
      project_id: string | null;
      file_id: string | null;
      filename: string | null;
    }[];
  }[];
};
```

Example:

```json
{
  "offset": 0,
  "limit": 20,
  "projects": [
    {
      "input": "sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 20,
      "count": 1,
      "total": 42,
      "error": null
    }
  ],
  "items": [
    {
      "index": 1,
      "selected": false,
      "source": "modrinth",
      "project_id": "AANobbMI",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "release_type": "release",
      "game_versions": ["1.21.1"],
      "loaders": ["fabric"],
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "download_url": "https://cdn.modrinth.com/sodium.jar",
      "hashes": [
        {
          "algorithm": "sha1",
          "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
        }
      ],
      "dependencies": [
        {
          "kind": "required",
          "target_type": "project",
          "source": "modrinth",
          "project_id": "P7dR8mSH",
          "file_id": null,
          "filename": null
        }
      ]
    }
  ]
}
```

### Notes

- **Pinned file deduplication**: With `--selected <FILE_ID>`, that file is emitted once at the top (`index` empty and `selected` `true` in TSV; `index` `null` and `selected` `true` in JSON) and deduplicated if it also appears on the current page.
- **Source pinning**: Without a `<source>:` prefix, active sources are tried in order and the first source resolving the project handles file lookup; an explicit `<source>:` locks lookup to that source.

---

## `mcpm-tools mods source files <PROJECT>...` (batch mode)

When multiple project arguments are supplied or multiple targets are piped via stdin, release files for all projects are printed sequentially in list form (TUI and `--selected` are unavailable in batch mode).

```text
mcpm-tools mods source files [OPTIONS] <[SOURCE:]PROJECT> <[SOURCE:]PROJECT>...
```

### Options

| Option | Description |
| --- | --- |
| `<[SOURCE:]PROJECT>...` | Multiple project targets; redirected stdin appends one target per non-empty line |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing defaults |
| `-g`, `--game-version <GAME_VERSION>` / `-l`, `--loader <LOADER>` / `--release-type <CHANNEL>` | Compatibility and channel filters applied to every project |
| `--offset <OFFSET>` / `--limit <LIMIT>` | Pagination offset and limit applied independently to each project |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | Control output columns and TSV header line |

See [README](../../README.md) for global options.

### Examples

```sh
# Query multiple projects across different sources
mcpm-tools mods source files modrinth:sodium curseforge:238222 --console

# Pipe targets via stdin and export TSV with headers
printf '%s\n' create create-steam-n-rails | mcpm-tools mods source files --tsv -H --limit 5

# Batch query and output a combined JSON report
printf '%s\n' sodium lithium | mcpm-tools mods source files -g 1.21.1 -l fabric --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Sequential project headers and file lists |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | Combined 14-column TSV across all projects |
| `json` | `--json` / `--format json` | Single `SourceFilesOutput` JSON object containing all `projects` and `items` |

### Output format

#### Console

Outputs each project block in input order:

```text
modrinth / AANobbMI
1 files shown · offset 0 · 42 matching files

1. Sodium 0.6.0
  ID: yaoBL9D9 · Version: mc1.21.1-0.6.0-fabric · release
  ...

curseforge / 238222
1 files shown · offset 0 · 180 matching files
...
```

#### TSV

Uses the same 14 columns as single-project mode (`source` and `project` distinguish each project's rows):

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

Uses the same `SourceFilesOutput` schema as single-project [`files`](#json), with `projects` recording per-target pagination and errors in input order and `items` flattened in project order:

```ts
type BatchSourceFilesOutput = SourceFilesOutput;
```

```json
{
  "offset": 0,
  "limit": 5,
  "projects": [
    {
      "input": "modrinth:sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 5,
      "count": 1,
      "total": 42,
      "error": null
    },
    {
      "input": "modrinth:missing-project",
      "source": "modrinth",
      "project_id": null,
      "offset": 0,
      "limit": 5,
      "count": 0,
      "total": null,
      "error": {
        "remote": false,
        "message": "project not found",
        "causes": [],
        "branches": [],
        "tips": []
      }
    }
  ],
  "items": [
    {
      "index": 1,
      "selected": false,
      "source": "modrinth",
      "project_id": "AANobbMI",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "release_type": "release",
      "game_versions": ["1.21.1"],
      "loaders": ["fabric"],
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "download_url": "https://cdn.modrinth.com/sodium.jar",
      "hashes": [],
      "dependencies": []
    }
  ]
}
```

### Notes

- **Partial failures**: If some projects fail in batch mode, remaining projects are still queried and emitted, and the command exits with code `1`. JSON records errors in `projects[].error`. Requesting `--tui` in batch mode exits with code `2`.
