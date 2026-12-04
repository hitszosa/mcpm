# Server mod sources

Search remote projects, browse published files, download archives, and identify server mods using a registered server's Minecraft version, loader, and `mods/` directory. For shared source configuration, search expressions, multi-source resolution, TUI controls, and column definitions, see [Remote mod sources](../mods/source.md). For server target selection, see [Server commands](README.md).

[简体中文](../../docs-zh/server/mods-source.md)

## Command entry

```text
mcpm mods source <COMMAND> [OPTIONS]
```

Every subcommand accepts `-s` / `--server <PATH>` pointing to a registered Local Server or Remote workspace (defaulting to `.`) and requires a server configured with a supported mod loader (`fabric`, `forge`, `neoforge`).

---

## `mcpm mods source search`

Search remote mod projects using the server's Minecraft version and loader as default compatibility filters.

```text
mcpm mods source search [OPTIONS] [QUERY]
```

### Options

Accepts all options from [standalone `mods source search`](../mods/source.md#mcpm-tools-mods-source-search), plus:

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults without clearing explicit `-g`, `-l`, or expression fields. |

### Examples

```sh
mcpm mods source search create -s ./my-server
mcpm mods source search "Steam 'n' Rails" --source curseforge -N
mcpm mods source search create --all-versions
mcpm mods source search create -g 1.21.1 -H --raw --columns source,name,id
```

### Behavior

- By default, queries filter by the server's Minecraft version and loader. These filters match declared platform compatibility and do not verify mod dependencies.
- Filter precedence is: `@version` / `@loader` expression fields > `-g` / `-l` options > server defaults. Use `@version *` or `@loader *` in the expression to clear a single default.
- In TUI, pressing `Enter` on a result opens its published files bound to the active source tab with the current compatibility filters; `Esc` returns to search.

---

## `mcpm mods source files`

Browse published files for remote mod projects using the server's compatibility defaults (alias: `file`).

```text
mcpm mods source files [OPTIONS] [[SOURCE:]PROJECT]...
```

### Options

Accepts all options from [standalone `mods source files`](../mods/source.md#mcpm-tools-mods-source-files), plus:

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults without clearing explicit `-g` or `-l` options. |

### Examples

```sh
mcpm mods source files sodium -s ./my-server
mcpm mods source files 688231 --all-versions
mcpm mods source files create -N --columns id,filename,dependencies
printf '%s\n' modrinth:sodium curseforge:238222 | mcpm mods source files -H --raw
```

### Behavior

- Positional targets and stdin lines are remote project IDs or exact slugs (optionally prefixed with `<source>:`), not local mod IDs.
- A single project without `-N` or explicit column flags opens the TUI; multiple projects automatically use list output.

---

## `mcpm mods source download`

Download compatible remote mod files to an explicit path or directory using the server's compatibility defaults.

```text
mcpm mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

Accepts all options from [standalone `mods source download`](../mods/source.md#mcpm-tools-mods-source-download), plus:

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
| `--all-versions` | Disable automatic server Minecraft version and loader defaults without clearing explicit `-g` or `-l` options. |

### Examples

```sh
mcpm mods source download sodium -s ./my-server -O ./downloads
mcpm mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar
mcpm mods source download curseforge:238222@file:5846710 -O ./downloads -f
```

### Behavior

- `mods source download` writes to `-o` or `-O` (defaulting to `.`), supports `-n` / `--dry-run` previewing, and does not modify the server's `mods/` directory.
- To download and install directly into the server's `mods/` directory, use `mcpm mods install` below.

---

## `mcpm mods install`

Download and install compatible remote mods directly into a registered server's `mods/` directory, always matching the server's declared loader.

```text
mcpm mods install [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### Options

Accepts the source, version selector, `-f`/`--force`, `-n`/`--dry-run`, and `-H`/`--headers` options from [standalone `mods source download`](../mods/source.md#mcpm-tools-mods-source-download), plus:

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.`. |
| `-g`, `--game-version <VERSION>` | Override the server's default Minecraft version filter. |
| `--all-versions` | Disable automatic Minecraft version filtering while still requiring the server's declared loader. |
| `--name <FILENAME>` | Save to a custom filename inside `mods/` (single target only). |

### Examples

```sh
mcpm mods install sodium lithium -s ./my-server
mcpm mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n
mcpm mods install curseforge:238222 -s ./my-server -f
printf '%s\n' sodium lithium | mcpm mods install -s ./my-server -H --raw
```

### Behavior

- **Dry run (`-n` / `--dry-run`)**: Runs multi-source resolution, disambiguation, and local filename collision checks (existing targets still fail without `-f`) without creating missing directories or writing files.
- **Required dependency notices**: When resolved or installed files declare upstream `Required` dependency projects not requested in the same batch, stderr prints `<source>:<project_id>` along with the requesting mods.
- **Duplicate mod ID warnings**: After writing files, if another enabled `.jar` with a different filename in `mods/` declares the same top-level `(loader, modid)`, stderr prints a warning listing the conflicting filenames.
- Both notices and warnings write exclusively to stderr, leave the exit code unchanged, and never pollute stdout. `install` never deletes pre-existing older mod files implicitly.

---

## `mcpm mods source identify`

Identify selected archives from the server's `mods/` directory against remote sources by file content digests.

```text
mcpm mods source identify [OPTIONS] [ITEM]...
```

### Options

Accepts the source, parallelism, column, `-f`/`--force`, `-H`/`--headers`, and `--no-cache` options from [standalone `mods source identify`](../mods/source.md#mcpm-tools-mods-source-identify) (excluding `--cache-dir`), plus server mod selection options:

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
| `[ITEM]...` | Automatic selectors tried in order: filename, exact mod ID, then exact display name. |
| `-a`, `--all` | Select every `.jar` and `.jar.disabled` file in the server's `mods/` directory. |
| `--file <PATH>` | Explicitly select a file relative to `mods/` (`mods/` prefix accepted); repeatable. |
| `--modid <ID>` | Explicitly select by exact mod ID; repeatable. |
| `--name <NAME>` | Explicitly select by exact display name; repeatable. |
| `--input <KIND>` | Interpretation for redirected stdin lines: `unspecified` (default, automatic), `file`, `modid`, or `name`. |

### Examples

```sh
mcpm mods source identify -s ./my-server -a
mcpm mods source identify create.jar --sources modrinth,curseforge -f
mcpm mods source identify --modid create --source modrinth --columns path,source,project,id,status
printf '%s\n' create | mcpm mods source identify --input modid -H --raw
```

### Behavior

- **Selection and empty input**: Provide at least one target via arguments, stdin, or `-a` / `--all`; invoking with no selection returns an error and exits nonzero. File paths must stay within the server's `mods/` directory (absolute paths and parent traversal are rejected); use `mcpm-tools mods source identify` for arbitrary local paths.
- **Nesting and deduplication**: Identification hashes complete archive contents and does not filter by Minecraft version or loader. Mod metadata is parsed only for mod ID or display name selectors; matching a nested declaration identifies its outer archive. Repeated selections of the same file are identified once.
- **Server cache**: Queries the server runtime's read-only mod cache by default. Pass `--no-cache` to disable cache lookup, or `-f` / `--force` to bypass cached hits and query selected sources directly. Populate identification cache entries with `mcpm mods cache --metas ident`.
- **Partial failures**: Selection, read, or single-source request errors write to stderr while remaining items continue; any failure produces a nonzero exit status.

---

## Shared behavior

### Compatibility defaults

`search`, `files`, and `download` automatically load the registered server's Minecraft version and loader:

| Setting | Effect |
| --- | --- |
| Default | Filters by both the server's Minecraft version and loader. |
| Explicit `-g` or `-l` | Overrides only the specified filter; the other keeps the server default. |
| `--all-versions` | Disables both automatic defaults while preserving explicit `-g`, `-l`, or expression filters. |

### Remote execution (SSH and Remote workspace)

All server `mods source` subcommands work identically across Local Servers, explicit `--ssh`, and registered Remote workspaces:

```sh
mcpm --ssh 'ssh user@host' mods source search create -s /srv/minecraft
mcpm --ssh 'ssh user@host' mods source identify -s /srv/minecraft -a
```

When targeting a remote server or using `--ssh`, server metadata lookup, mod selection, file reading, cache checks, remote source requests, and download verification execute on the remote host; interactive TUI and terminal output stay local.
