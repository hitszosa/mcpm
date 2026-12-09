# Browse release files for a server (`mcpm mods source files`)

Browse release files for remote mod projects (alias `file`) using a registered server's Minecraft version and loader as default compatibility filters. For standalone usage, see [`mcpm-tools mods source files`](../../../mods/source/files.md).

[简体中文](../../../../docs-zh/server/mods/source/files.md)

---

## `mcpm mods source files <PROJECT>`

Query release files compatible with the current server for a single remote project, opening the interactive TUI file browser by default on a terminal, with `--selected` to pin a specific file to the top.

```text
mcpm mods source files [OPTIONS] <[SOURCE:]PROJECT>
```

### Options

| Option | Description |
| --- | --- |
| `<[SOURCE:]PROJECT>` | Remote platform project ID or exact slug (not a local mod ID); optional `<source>:` prefix pins the source |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults; preserves explicit `-g` or `-l` |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing defaults |
| `--selected <FILE_ID>` | Pin a specific file to the top regardless of current page or filters (single project only) |
| `-g`, `--game-version <GAME_VERSION>` | Override the server's default Minecraft version filter |
| `-l`, `--loader <LOADER>` | Override the server's default loader filter (alias `--loaders`); repeatable or comma-separated |
| `--release-type <CHANNEL>` | Filter by release channel before pagination: `release`, `beta`, `alpha` |
| `--offset <OFFSET>` | Number of matching files to skip; defaults to `0` |
| `--limit <LIMIT>` | Maximum matching files returned (newest first); defaults to `page_limit` in `sources.toml` |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | Control output columns and TSV header line; selecting columns switches terminal default to `console` |

See [README](../../../README.md) for global options.

### Examples

```sh
# Browse Sodium release files in the interactive TUI using server defaults
mcpm mods source files sodium -s ./my-server

# Disable server defaults to view all releases for a project
mcpm mods source files 688231 --all-versions

# Select file ID, filename, and dependency columns in Console mode
mcpm mods source files create --console --columns id,filename,dependencies

# Output a JSON report
mcpm mods source files sodium --json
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

See [`mcpm-tools mods source files`](../../../mods/source/files.md#tui) for layout regions and keybindings.

#### Console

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

Outputs all 14 columns by default (`index`, `selected`, `source`, `project`, `id`, `name`, `version`, `release`, `game_versions`, `loaders`, `filename`, `size`, `dependencies`, `url`); see [`mcpm-tools mods source files`](../../../mods/source/files.md#tsv) for full column and letter definitions:

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../../../mods/cache.md#json)):

```ts
type ServerSourceFilesOutput = {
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

- **Remote identifiers**: Targets expect platform project IDs or exact slugs rather than local mod IDs; use [`mcpm mods source identify`](identify.md) first to look up remote project IDs for installed mods.

---

## `mcpm mods source files <PROJECT>...` (batch mode)

When multiple project arguments are supplied or multiple targets are piped via stdin, release files compatible with the server are output sequentially across all projects (TUI and `--selected` are unavailable in batch mode).

```text
mcpm mods source files [OPTIONS] <[SOURCE:]PROJECT> <[SOURCE:]PROJECT>...
```

### Options

| Option | Description |
| --- | --- |
| `<[SOURCE:]PROJECT>...` | Multiple remote project targets; redirected stdin appends one target per non-empty line |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--all-versions` | Disable automatic server version and loader defaults |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing defaults |
| `-g`, `--game-version` / `-l`, `--loader` / `--release-type` | Compatibility and release channel filters applied to every project |
| `--offset <OFFSET>` / `--limit <LIMIT>` | Pagination offset and limit applied independently to each project |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | Control output columns and TSV header line |

See [README](../../../README.md) for global options.

### Examples

```sh
# Pipe multiple projects via stdin and print TSV with headers
printf '%s\n' modrinth:sodium curseforge:238222 | mcpm mods source files -s ./my-server --tsv -H

# Batch query and output a combined JSON report
mcpm mods source files sodium lithium -s ./my-server --limit 5 --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Sequential project headers and file lists |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | Combined 14-column TSV |
| `json` | `--json` / `--format json` | Single `ServerSourceFilesOutput` JSON object containing all `projects` and `items` |

### Output format

#### Console

Outputs per-project blocks in input order using the same layout as single-project mode.

#### TSV

Uses the same 14 columns as single-project mode (`source` and `project` identify each row's project):

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

Uses the same `ServerSourceFilesOutput` schema as single-project [`files`](#json):

```ts
type ServerBatchSourceFilesOutput = ServerSourceFilesOutput;
```

```json
{
  "offset": 0,
  "limit": 5,
  "projects": [
    {
      "input": "sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 5,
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
      "hashes": [],
      "dependencies": []
    }
  ]
}
```

### Notes

- **Partial failures and exit codes**: If some projects fail to resolve, remaining projects are still queried and printed, and the command exits with code `1`. Requesting `--tui` in batch mode exits with code `2`.
