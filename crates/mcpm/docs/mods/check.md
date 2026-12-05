# Mod dependency check

Statically check mod dependencies in a directory to detect missing requirements, incompatible versions, conflicts, duplicate top-level mods, and unreadable archives, reporting health through the exit status. To inherit a registered server's loader and runtime environment automatically, see [Server mod management](../server/mods.md#mcpm-mods-check).

[简体中文](../../docs-zh/mods/check.md)

## `mcpm-tools mods check`

Run a static dependency health check against a standalone mod directory or modpack folder. Designed for pre-launch verification and scripted checks.

```text
mcpm-tools mods check [OPTIONS] [DIR]
```

### Arguments

| Argument | Description |
| --- | --- |
| `[DIR]` | Directory containing mod files. Defaults to `.`. Only the top level of the directory is scanned. |

### Options

| Option | Description |
| --- | --- |
| `-l`, `--loader <LOADER>` | Select a loader (`forge`, `neoforge`, `fabric`). Repeat or separate with commas; omit to try all supported loaders. |
| `-L`, `--loaders <LOADERS>` | Comma-separated loader list; combines with `--loader`. |
| `--no-cache` | Bypass the default read-only mod cache and identify files directly. Conflicts with `--cache-dir`. |
| `--cache-dir <PATH>` | Use an initialized cache directory instead of `~/.mcpm/cache/mods` on the target host. |
| `-p`, `--parallelism <COUNT>` | Maximum number of mod files identified concurrently (positive integer). Defaults to the configured runtime parallelism. |
| `--external <LOADER:MODID[:VERSION]>` | Declare an external component such as `fabric:minecraft:1.21.1`. Repeat to add more; omitting the version matches by identity alone. |
| `--include-disabled` | Include `.jar.disabled` files in the scan and check. By default, only enabled `.jar` files are scanned. |
| `--allow-incomplete` | Treat mod identification failures as warnings instead of failing the exit status. |
| `-H`, `--headers` | Print the TSV header row in Raw mode; ignored in Console. |
| `--ssh <COMMAND>` / `--ssh-daemon <PATH>` | Scan the directory and analyze dependencies on the remote host while presenting results locally. |

### Examples

```sh
mcpm-tools mods check ./mods --loader fabric --external fabric:minecraft:1.21.1
mcpm-tools mods check ./mods -l neoforge --include-disabled -p 4
mcpm-tools mods check ./mods --allow-incomplete
mcpm-tools --raw mods check ./mods -l fabric -H
mcpm-tools --ssh 'ssh user@host' mods check /srv/pack/mods -l fabric
```

### What is checked

The command reports the following problem categories:

- **Missing required dependency (`missing_dependency`)**: A mod declares a `required` dependency with no matching candidate in the directory or `--external`.
- **Incompatible version (`incompatible_version`)**: Candidates exist for the target mod ID, but none satisfies the declared version constraint.
- **Unverified required dependency (`unverified_dependency`)**: Available version or constraint information is insufficient to confirm compatibility.
- **Conflict detected (`conflict_detected`)**: A mod declares `breaks` or `conflicts`, and a present candidate matches the incompatible range.
- **Unverified conflict (`unverified_conflict`)**: A conflict target is present, but compatibility cannot be determined.
- **Duplicate top-level mod (`duplicate_primary`)**: More than one top-level mod declaration shares the same `(loader, modid)`. Equal versions still count as duplicates. Nested mods and `--external` components do not count as duplicate top-level mods.

`optional`, `recommended`, and `suggested` declarations do not fail the check. For each dependency relation, any single matching candidate satisfies the requirement.

### Exit status

| Outcome | Exit code | Meaning |
| --- | --- | --- |
| Healthy | `0` | No problems were found, and all scanned files were identified (or `--allow-incomplete` was passed). |
| Failed | `1` | At least one problem was found, or identification failed without `--allow-incomplete`. A concise summary is written to stderr. |

Directory read errors, invalid arguments, and remote connection failures also exit with a nonzero status and report the error cause chain on stderr.

## Shared behavior

### Output modes

- **Console (terminal stdout)**: Prints a colored problem tree when issues exist, or a pass/warning status line when none exist. On failure, writes a concise summary line to stderr.
- **Raw (`--raw` or redirected stdout)**: Writes one 7-column TSV row per problem:

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
```

Column definitions:

| Column | Description |
| --- | --- |
| `issue_kind` | Problem category: `duplicate_primary`, `missing_dependency`, `incompatible_version`, `unverified_dependency`, `conflict_detected`, or `unverified_conflict`. |
| `loader` | Loader identifier. |
| `modid` | Target mod ID (or the duplicated mod ID for `duplicate_primary`). |
| `declared_by` | Source mod ID declaring the relation; blank for `duplicate_primary`. |
| `relation_kind` | Declared relation kind (`required`, `breaks`, `conflicts`); blank for `duplicate_primary`. |
| `version_req` | Declared version requirement; blank for `duplicate_primary`. |
| `candidate_state` | Candidate summary: `missing`, `duplicate_primary:<count>`, `unmatched:<count>`, `matched:<count>`, or `unknown:<count>`. |

In Raw mode, passing checks write no prose to stdout. When `-H` / `--headers` is passed, only the header row is written.

See [common options](../README.md#common-options) for global output, color, and logging flags.
