# `mcpm-tools mods cache`

Explicitly import selected mod archives into the content cache and compute or refresh loader metadata (`meta`) and remote source identification matches (`ident`).

[简体中文](../../docs-zh/mods/cache.md)

## Command form

```text
mcpm-tools mods cache [OPTIONS] [INPUT]...
```

## Arguments and options

| Option | Description |
| --- | --- |
| `[INPUT]...` | Mod queries matched by filename, exact modid, then exact display name; redirected stdin appends one query per line. |
| `--file <FILE>` | Match by file path only; repeatable. |
| `--modid <MODID>` | Match by exact modid only; repeatable. |
| `--name <NAME>` | Match by exact display name only; repeatable. |
| `-a`, `--all` | Select every `.jar` and `.jar.disabled` file in the source directory; conflicts with queries. |
| `--input <TYPE>` | Interpret stdin lines as `unspecified` (default), `file`, `modid`, or `name`. |
| `-d`, `--directory <PATH>` | Source directory for relative filenames, modid/name lookup, and `--all`; defaults to `.`. |
| `--cache-dir <PATH>` | Target initialized cache directory; defaults to `~/.mcpm/cache/mods` (initialized automatically if absent or empty). |
| `--mode <MODE>` | Import strategy for new objects: `copy` (default), `hard-link`, or `prefer-hard-link` (falls back to copy only when hard links are unsupported). |
| `--metas <METAS>` / `--meta <META>` | Select metadata categories to generate: `meta` (loader metadata) and/or `ident` (remote source matches); defaults to both, and explicit choices replace defaults. |
| `--no-metas` | Import file content only without computing metadata; conflicts with `--metas` and `--meta`. |
| `--sources <SOURCES>` / `--source <SOURCE>` | Select remote sources queried during `ident` (default: `modrinth,curseforge`; supports `curseforge@KEY`). |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | Restrict loaders parsed during `meta` (`forge`, `neoforge`, `fabric`). |
| `-f`, `--force` | Reidentify requested results even when valid cached results already exist. |
| `-p`, `--parallelism <COUNT>` | Maximum concurrent files during scanning, import, and identification (default: `10`). |
| `--details` | Print per-file records in Console mode; Raw mode always writes per-file JSON. |

## Examples

```sh
# Cache all mods in a directory along with loader metadata and source matches
mcpm-tools mods cache -d ./mods -a -p 4

# Cache loader metadata only without contacting remote sources
mcpm-tools mods cache -d ./mods -a --metas meta

# Force refresh Modrinth identification for a single archive
mcpm-tools mods cache ./mods/sodium.jar --meta ident --source modrinth -f

# Cache mods on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods cache -d /srv/mods -a --details
```

## Caching and deduplication behavior

- **Whole-archive storage and deduplication**: Even when a nested mod matches by ID or name, the entire outer JAR is imported. Objects deduplicate by BLAKE3 content hash; existing objects are reused without replacing or relinking the source file.
- **Hard-link write protection**: Importing new objects with `hard-link` or `prefer-hard-link` shares the cache object's write protection with the source file. Replace files by name rather than editing them in place.
- **Independent reuse and refresh**: `meta` and `ident` are stored and reused independently. A full cache hit without `-f` / `--force` requires no network access. Only verified positive source matches are persisted (unmatched responses succeed without writing); successful loader non-recognition is cached to speed up future lookups.
- **Remote execution**: With `--ssh`, path resolution, cache storage, remote provider requests, and API keys execute on the target host.

## Output modes and error handling

- **Console mode (default in a terminal)**: Displays separate progress bars and completion notices for import, loader metadata, and source identification, followed by file, added/reused object, and failure counts. Pass `--details` to include per-file records.
- **Raw mode (`--raw` or redirected stdout)**: Emits one JSON object per selected file in selection order (including path, cache ID, status, and per-source identification results) with no trailing summary line.
- **Empty selection and failure policy**: Passing no targets and omitting `-a` / `--all` prints usage guidance to stderr and exits non-zero. Individual file failures report diagnostics and continue; completed writes are retained, and any failure causes a non-zero exit status.

## Shared behavior

See [Mod commands](README.md#shared-behavior) for target selection, loader filters, and SSH execution.
