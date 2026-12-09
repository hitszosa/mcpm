# Install server mods (`mcpm mods install`)

Download compatible mods directly from remote platforms and install them into a registered server's `mods/` directory, automatically applying the server's declared loader and Minecraft version and reporting missing required upstream projects and duplicate top-level mod IDs after installation. To download to an arbitrary directory without writing to `mods/`, see [`mcpm mods source download`](source/download.md).

[简体中文](../../../docs-zh/server/mods/install.md)

---

## `mcpm mods install`

Resolve remote projects or exact version/file selectors, verify file size and content hashes, and install into the server's `mods/` directory while filtering by the server's declared loader.

```text
mcpm mods install [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

| Option | Description |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | Install targets (platform project ID or exact slug) supporting source prefixes and `@<version>` / `@file:<file_id>` selectors; redirected stdin appends one item per line |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `-g`, `--game-version <VERSION>` | Override the server's default Minecraft version filter (applies when no file ID is specified) |
| `--all-versions` | Disable the server's default Minecraft version filter while keeping the server's declared loader filter |
| `--name <FILENAME>` | Custom filename saved inside `mods/` (single target only) |
| `--source <SOURCE>` / `--sources <SOURCES>` | Source list replacing `sources.toml` defaults |
| `--mod-version <VERSION>` | Match an exact author-declared version string (single target only; mutually exclusive with `--file-id` and inline `@`) |
| `--file-id <FILE_ID>` | Install a specific platform file ID directly (single target only; mutually exclusive with `--mod-version` and inline `@`) |
| `--release-type <CHANNEL>` | Filter by release channel when no file ID is specified: `release`, `beta`, `alpha` |
| `-f`, `--force` | Overwrite an existing file with the same name in `mods/` after verification succeeds |
| `-n`, `--dry-run` | Resolve targets, check version ambiguity and filename collisions without creating directories or writing files |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | Override mirror routing order and timeouts on the execution host |

See [README](../../README.md) for global options.

### Examples

```sh
# Install multiple latest compatible mods for a server
mcpm mods install sodium lithium -s ./my-server

# Preview an exact version with a custom filename
mcpm mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n

# Install from an explicit source and allow overwriting an existing filename
mcpm mods install curseforge:238222 -s ./my-server -f

# Batch install via stdin
printf '%s\n' sodium lithium | mcpm mods install -s ./my-server

# Output a JSON report including post-install notices
mcpm mods install sodium -s ./my-server --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals and redirected output, `--console` | Per-file installation details, bottom summary line, and post-install dependency and duplicate ID notices on `stderr` |
| `json` | `--json` / `--format json` | Single JSON object containing `summary`, `items`, and `notices` |

### Output format

#### Console

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: /srv/my-server/mods/sodium-fabric-0.6.0+mc1.21.1.jar

Installed 1 mod file(s).
```

When installed files declare required upstream projects absent from this batch, or when another enabled `.jar` with a different filename in `mods/` declares the same top-level `(loader, modid)`, notices are printed to `stderr`:

```text
Notice: upstream required dependencies were not requested in this batch:
  - modrinth:P7dR8mSH (required by Sodium)

Warning: duplicate enabled top-level mod IDs detected in `mods/`:
  - fabric:sodium in sodium-fabric-0.6.0+mc1.21.1.jar also declared by sodium-fabric-0.5.11.jar
```

#### JSON

Schema (`ErrorObject` is defined in [`mods cache`](../../mods/cache.md#json)):

```ts
type ServerModsInstallOutput = {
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
  };
};
```

Example:

```json
{
  "destination": "/srv/my-server/mods",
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
      "path": "/srv/my-server/mods/sodium-fabric-0.6.0+mc1.21.1.jar",
      "dry_run": false,
      "error": null,
      "candidates": null
    }
  ],
  "notices": {
    "required_dependencies": [
      {
        "source": "modrinth",
        "project_id": "P7dR8mSH",
        "required_by": ["Sodium"]
      }
    ],
    "duplicate_modids": []
  }
}
```

### Notes

- **Post-install notices and older versions**: Required dependency notices and duplicate top-level mod ID warnings do not alter the exit code. `install` leaves older files in `mods/` intact; remove outdated versions with [`mcpm mods remove`](lifecycle.md#mcpm-mods-remove).
- **Ambiguous versions and failures**: When an exact version matches multiple candidate files, an interactive terminal prompts you to choose one. Non-interactive runs and JSON mode record status `ambiguous` with ready-to-use `exact_target` strings and exit with code `1`.
