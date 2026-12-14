# Download remote archives for a server (`mcpm mods source download`)

Download remote mod files to a specified directory or file path (without writing to the server's `mods/` directory) using a registered server's Minecraft version and loader as default compatibility filters. To install directly into the server's `mods/` directory, use [`mcpm mods install`](../install.md); for standalone usage, see [`mcpm-tools mods source download`](../../../mods/source/download.md).

[简体中文](../../../../docs-zh/server/mods/source/download.md)

---

## `mcpm mods source download`

Automatically apply the server's Minecraft version and loader, verify file size and content hashes, and save mod files to `-o` or `-O`.

```text
mcpm mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

| Option | Description |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | Download targets (platform project ID or exact slug) supporting source prefixes and `@<version>` / `@file:<file_id>` selectors; redirected stdin appends one item per line |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults; preserves explicit `-g` or `-l` |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing defaults |
| `--mod-version <VERSION>` | Match an exact author-declared version string (single target only; mutually exclusive with `--file-id` and inline `@`) |
| `--file-id <FILE_ID>` | Download a specific platform file ID directly (single target only; mutually exclusive with `--mod-version` and inline `@`) |
| `--release-type <CHANNEL>` | Filter by release channel when no file ID is specified: `release`, `beta`, `alpha` |
| `-g`, `--game-version <GAME_VERSION>` | Override the server's default Minecraft version filter |
| `-l`, `--loader <LOADER>` | Override the server's default loader filter (alias `--loaders`); repeatable or comma-separated |
| `-o`, `--output <FILE>` | Write to an explicit file path (single target only; mutually exclusive with `-O`) |
| `-O`, `--output-dir <DIR>` | Write into a destination directory (mutually exclusive with `-o`); defaults to `.` when both `-o` and `-O` are omitted |
| `-f`, `--force` | Overwrite an existing file at the destination path after verification succeeds |
| `-n`, `--dry-run` | Resolve targets, check version ambiguity and filename collisions without creating directories or writing files |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |

See [README](../../../README.md) for global options.

### Examples

```sh
# Download the latest Sodium compatible with the server into a directory
mcpm mods source download sodium -s ./my-server -O ./downloads

# Download an exact version to a specific file path
mcpm mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar

# Download directly by platform file ID and allow overwriting
mcpm mods source download curseforge:238222@file:5846710 -O ./downloads -f

# Output a JSON download report
mcpm mods source download sodium -O ./downloads --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file download details and bottom summary line |
| `json` | `--json` / `--format json` | Single JSON object containing `summary` and `items` |

### Output format

#### Console

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: ./downloads/sodium-fabric-0.6.0+mc1.21.1.jar

Downloaded 1 mod file(s).
```

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../../../mods/cache.md#json)):

```ts
type ServerSourceDownloadOutput = {
  destination: string;
  dry_run: boolean;
  summary: {
    total: number;
    succeeded: number;
    failed: number;
    ambiguous: number;
  };
  items: {
    index: number;
    input: string;
    status: "completed" | "failed" | "ambiguous";
    source: string | null;
    project_id: string | null;
    project_name: string | null;
    file_id: string | null;
    name: string | null;
    version: string | null;
    filename: string | null;
    size: number | null;
    path: string | null;
    dry_run: boolean;
    error: ErrorObject | null;
    candidates:
      | {
          file_id: string;
          name: string;
          filename: string;
          release_type: "release" | "beta" | "alpha" | "unknown";
          game_versions: string[];
          loaders: string[];
          size: number;
          exact_target: string;
        }[]
      | null;
  }[];
  notices: null;
};
```

Example:

```json
{
  "destination": "./downloads",
  "dry_run": false,
  "summary": {
    "total": 1,
    "succeeded": 1,
    "failed": 0,
    "ambiguous": 0
  },
  "items": [
    {
      "index": 1,
      "input": "sodium",
      "status": "completed",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "project_name": "Sodium",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "path": "./downloads/sodium-fabric-0.6.0+mc1.21.1.jar",
      "dry_run": false,
      "error": null,
      "candidates": null
    }
  ],
  "notices": null
}
```

### Notes

- **Difference from `mods install`**: `source download` writes files to `-o` / `-O` (defaulting to `.`) and sets `notices` to `null` in JSON. To install into the server's `mods/` directory with post-install dependency and duplicate mod ID notices, use [`mcpm mods install`](../install.md).
- **Ambiguous versions and failures**: When an exact version matches multiple candidates, an interactive terminal prompts for a choice; non-interactive runs and JSON mode record `ambiguous` with candidate details and exit with code `1`.
