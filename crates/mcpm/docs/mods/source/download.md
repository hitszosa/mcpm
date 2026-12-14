# Download remote archives (`mcpm-tools mods source download`)

Download one or more mod files from remote platforms onto the local machine or an `--ssh` remote host, verifying file size and content hashes before writing to disk. To apply server defaults automatically, see [`mcpm mods source download`](../../server/mods/source/download.md); to install directly into a server's `mods/` directory, see [`mcpm mods install`](../../server/mods/install.md).

[简体中文](../../../docs-zh/mods/source/download.md)

---

## `mcpm-tools mods source download`

Resolve project or exact version/file selectors, verify filename collisions and file integrity, and write mod archives to the target directory or file path.

```text
mcpm-tools mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

| Option | Description |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | Download targets supporting source prefixes and inline version or file ID selectors; redirected stdin appends one target per line |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing `sources.toml` defaults |
| `--mod-version <VERSION>` | Match an exact author-declared version string (single target only; mutually exclusive with `--file-id` and inline `@`) |
| `--file-id <FILE_ID>` | Download a specific platform file ID directly (single target only; mutually exclusive with `--mod-version` and inline `@`) |
| `--release-type <CHANNEL>` | Filter by release channel when no file ID is specified: `release`, `beta`, `alpha` |
| `-g`, `--game-version <GAME_VERSION>` | Filter by Minecraft version when no file ID is specified |
| `-l`, `--loader <LOADER>` | Filter by loader when no file ID is specified (alias `--loaders`); repeatable or comma-separated |
| `-o`, `--output <FILE>` | Write to an explicit file path (single target only; mutually exclusive with `-O`) |
| `-O`, `--output-dir <DIR>` | Write into a destination directory (mutually exclusive with `-o`); defaults to `.` when both `-o` and `-O` are omitted |
| `-f`, `--force` | Overwrite an existing file at the destination path after verification succeeds |
| `-n`, `--dry-run` | Resolve targets, check version ambiguity and filename collisions without creating directories or writing files |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |

See [README](../../README.md) for global options.

### Examples

```sh
# Download the latest Sodium for 1.21.1 Fabric into a directory
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads

# Preview an exact version download with a custom output path
mcpm-tools mods source download sodium@mc1.21.1-0.6.0-fabric -g 1.21.1 -l fabric -o ./sodium.jar -n

# Download directly by source and file ID
mcpm-tools mods source download curseforge:238222@file:5846710 -O ./downloads

# Batch download multiple mods via stdin
printf '%s\n' sodium lithium | mcpm-tools mods source download -g 1.21.1 -l fabric -O ./downloads

# Output a JSON download report
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file download details and bottom summary line |
| `json` | `--json` / `--format json` | Single JSON object containing `summary` and `items` |

### Output format

#### Console

On a terminal, renders progress bars on `stderr` and prints per-file details and a summary on `stdout`:

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: ./downloads/sodium-fabric-0.6.0+mc1.21.1.jar

Downloaded 1 mod file(s).
```

When stdout is redirected, file sizes are printed as exact byte counts (`<N> bytes`). With `-n` / `--dry-run`, headings include `[dry-run]` and the summary reads `Dry run: would download ...`.

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../cache.md#json)):

```ts
type SourceDownloadOutput = {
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
  notices: {
    required_dependencies: {
      source: string;
      project_id: string;
      required_by: string[];
    }[];
    duplicate_modids: {
      loader: string;
      modid: string;
      installed_filename: string;
      existing_filenames: string[];
    }[];
  } | null;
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

- **Target selectors**: Omitting `@` downloads the newest compatible release; `@<version>` (or `--mod-version`) matches an exact version string; `@file:<file_id>` (or `--file-id`) selects a specific file directly.
- **Ambiguous versions**: When an exact version matches multiple candidate files, an interactive terminal prompts you to choose one. Non-interactive runs and JSON mode record status `ambiguous` and include ready-to-use `exact_target` strings (`<source>:<project_id>@file:<file_id>`) in `candidates`.
- **Verification and overwriting**: Downloads verify file size and SHA-1 / SHA-256 / SHA-512 digests before finalizing to disk; an existing target file fails unless `-f` is passed. Any failed or ambiguous item exits with code `1`. `notices` is always `null` for `source download` (populated only by `mcpm mods install`).
