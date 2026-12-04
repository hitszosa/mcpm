# Enabling, disabling, and removing mods (`enable`, `disable`, `remove`)

Enable, disable, or safely remove outer mod archives in a directory while checking for newly introduced dependency breakage and conflicts before modifying files. To run these commands against a registered server's loader and runtime environment, see [Server mod management](../server/mods.md#mcpm-mods-enable).

[简体中文](../../docs-zh/mods/lifecycle.md)

## `mcpm-tools mods enable`

Rename disabled `.jar.disabled` files to `.jar` after checking whether enabling them introduces missing required dependencies, incompatible versions, declared conflicts, or duplicate top-level mod IDs.

```text
mcpm-tools mods enable [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. See [Target selection and empty input contract](README.md#target-selection-and-empty-input-contract). |
| `-d`, `--directory <PATH>` | Target mod directory; defaults to `.`. |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification and impact analysis; see [Loader selection](README.md#loader-selection). |
| `-f`, `--force` | Proceed despite detected dependency impacts and overwrite an existing regular file at the destination path. |
| `-n`, `--dry-run` | Preview planned state changes and dependency impacts without modifying files on disk. |
| `-H`, `--headers` | Print the TSV header row in Raw mode; ignored in Console. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file identifications during impact analysis. |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache lookup; see [Read-only metadata cache](README.md#read-only-metadata-cache). |

### Examples

```sh
mcpm-tools mods enable sodium -d ./mods
mcpm-tools mods enable --file sodium-fabric.jar.disabled -d ./mods -n
mcpm-tools mods enable -a -d ./mods -f
mcpm-tools --raw mods enable sodium -d ./mods -H
```

### Behavior

- Files already ending in `.jar` succeed idempotently with status `already_enabled`.
- Impact checks report only newly introduced problems (missing or incompatible required dependencies, declared `breaks`/`conflicts`, and duplicate top-level `loader:modid` entries). Pre-existing unrelated issues in the directory do not block the operation.
- When the destination `.jar` path already exists as a regular file, the command fails unless `-f` / `--force` is passed. Confirming a dependency warning interactively (`y`) allows dependency impacts only and never enables file overwriting.
- Raw mode emits 4-column TSV: `source_path`, `target_path`, `status`, and `dry_run`, where `status` is `enabled` or `already_enabled`.

---

## `mcpm-tools mods disable`

Rename enabled `.jar` files to `.jar.disabled` after checking whether remaining enabled mods lose any required dependencies.

```text
mcpm-tools mods disable [OPTIONS] [INPUT]...
```

### Options

Accepts the same options as `mcpm-tools mods enable`.

### Examples

```sh
mcpm-tools mods disable sodium -d ./mods
mcpm-tools mods disable --modid iris -d ./mods -n
printf '%s\n' sodium iris | mcpm-tools mods disable -d ./mods --input modid -f
```

### Behavior

- Files already ending in `.jar.disabled` succeed idempotently with status `already_disabled`.
- Impact checks report only newly broken required dependencies on remaining enabled mods; pre-existing unrelated issues in the directory do not block the operation.
- When the destination `.jar.disabled` path already exists as a regular file, the command fails unless `-f` / `--force` is passed.
- Raw mode emits 4-column TSV: `source_path`, `target_path`, `status`, and `dry_run`, where `status` is `disabled` or `already_disabled`.

---

## `mcpm-tools mods remove`

Safely delete regular outer `.jar` and `.jar.disabled` files inside a mod directory (alias: `rm`). Cache entries are never affected.

```text
mcpm-tools mods remove [OPTIONS] [INPUT]...
mcpm-tools mods rm [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | Select target mods; empty selection exits non-zero. |
| `-d`, `--directory <PATH>` | Target mod directory; defaults to `.`. |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders used for identification and impact analysis. |
| `-y`, `--yes` | Confirm removing every mod file when `-a` / `--all` is used (required in Raw or non-interactive mode). |
| `-f`, `--force` | Proceed despite detected dependency impacts (also satisfies `-a` / `--all` confirmation). |
| `-n`, `--dry-run` | Preview planned removals and dependency impacts without deleting files. |
| `-H`, `--headers` | Print the TSV header row in Raw mode; ignored in Console. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent file identifications during impact analysis. |
| `--no-cache` / `--cache-dir <PATH>` | Control read-only metadata cache lookup. |

### Examples

```sh
mcpm-tools mods remove sodium -d ./mods
mcpm-tools mods rm --file fabric-api.jar -d ./mods -n
mcpm-tools mods remove -a -d ./mods -y
mcpm-tools --raw mods rm sodium -d ./mods -H
```

### Behavior

- Removes only regular `.jar` and `.jar.disabled` files directly inside the target directory; cache directories and cached objects are never touched.
- Removing only `.jar.disabled` files or emptying the entire directory with `-a` / `--all` skips dependency blocking. Removing a subset of enabled `.jar` files checks whether remaining enabled mods lose any required dependencies.
- With `-a` / `--all`, Console mode displays the file count and total size and prompts for confirmation; Raw or non-interactive mode requires `-y` / `--yes` (or `-f` / `--force`).
- Raw mode emits 4-column TSV: `path`, `filename`, `size`, and `status`, where `status` is `removed` or `would_remove`.

---

## Shared safety and interaction behavior

### Dependency impact blocking and confirmation

- **Console mode (interactive terminal)**: When new dependency impacts are detected or `remove -a` is requested, affected items are listed on stderr and confirmation `[y/N]` is read from the controlling terminal. Confirming operates strictly on the frozen file list from the check so newly added files are never modified unexpectedly. Cancelling leaves disk untouched and exits non-zero. Interactive confirmation reads the controlling terminal directly and does not interfere with piped stdin queries.
- **Raw or non-interactive mode**: Detected dependency impacts fail immediately with a non-zero exit status, listing affected dependencies on stderr; pass `-f` / `--force` to override.
- **Force override (`-f` / `--force`)**: Skips confirmation, executes immediately, and prints any ignored dependency impacts as warnings on stderr without polluting stdout.

### Outer archive protection and path safety

- **Nested sub-mod protection**: When `--modid`, `--name`, or positional queries match only nested sub-mods inside an outer archive (with no top-level match), the command refuses to modify the host archive implicitly and prints the outer filename with a tip to pass `--file <OUTER_JAR>`.
- **Strict file boundaries**: Symbolic links (including symlink destination targets), directories, non-regular files, and paths outside the target directory are always rejected, even when `-f` / `--force` is specified.
- **Remote execution**: With `--ssh`, target resolution, impact analysis, and file operations run on the remote host while confirmation prompts and output rendering stay local.
