> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# Mod cache management

`mcpm-tools cache` explicitly manages content and named metadata in `~/.mcpm/cache/mods` (supports `--ssh` to run on a remote host via `kaccod`).

- Each entry is identified by a complete 64-character lowercase hexadecimal BLAKE3. Identical content is stored once.
- `meta` and `ident` are metadata names, containing Loader declarations and source matches respectively.
- `import` stores content only. It never calculates, refreshes, or reads these metadata snapshots.
- `mods info/list` and `mods source identify` query existing caches without writing. Use [`mods cache`](../mods/cache.md) or [`server mods cache`](../server/mods.md#mcpm-mods-cache) for selected-file caching.

## Commands

```sh
mcpm-tools cache init --directory /path/to/cache
mcpm-tools cache import example.jar another.jar
mcpm-tools cache import example.jar --mode hard-link --json
mcpm-tools cache list
mcpm-tools cache list --tsv -H --columns blake3,size,metadatas
mcpm-tools cache list --details --json
mcpm-tools cache info HASH1 HASH2 --columns blake3,status,metadatas
mcpm-tools cache info --all --json
printf '%s\n' HASH1 HASH2 | mcpm-tools cache info --tsv -H
mcpm-tools cache refresh HASH1 HASH2 meta --loaders fabric,forge
mcpm-tools cache refresh HASH1 ident --source modrinth --source curseforge
mcpm-tools cache refresh --all meta --json
mcpm-tools cache refresh --all meta --parallelism 4
mcpm-tools cache refresh --all ident --details
mcpm-tools cache refresh HASH1 meta --short
printf '%s\n' HASH1 HASH2 | mcpm-tools cache refresh ident
mcpm-tools cache verify HASH1 HASH2
mcpm-tools cache verify --all --tsv -H
mcpm-tools cache verify --all --autoremove --tsv -H --columns blake3,status,reason,removal
mcpm-tools cache verify --all --parallelism 4 --json
mcpm-tools cache verify --all --details
mcpm-tools cache verify --all --autoremove
mcpm-tools cache export HASH1 restored.jar another-copy.jar
mcpm-tools cache remove HASH1
mcpm-tools cache remove --all --yes --json
mcpm-tools cache rebuild-index --json
```

| Command | Behavior |
| --- | --- |
| `init` | Initialize a missing/empty directory, or accept an existing valid cache |
| `import PATH...` | Import/reuse content without calculating metadata |
| `list` | Inventory entries, including invalid content types and orphan metadata; BLAKE3 only by default |
| `info [HASH]...` | Inspect content and selected metadata without identification or refresh |
| `refresh [HASH]... meta` | Refresh selected Loader results |
| `refresh [HASH]... ident` | Refresh selected source results |
| `verify [HASH]...` | Verify content BLAKE3 without reading or validating metadata |
| `export HASH PATH...` | Export to absent destinations with existing parents |
| `remove [HASH]...` | Remove selected content and all owned metadata names; `--all` selects the complete inventory |
| `rebuild-index` | Rebuild the optional imohash index from verified content |

`--directory PATH` can appear before or after a cache subcommand. Explicit roots must already be initialized; the default root initializes when absent/empty. Directory format is version 3. Nonempty unmarked roots, malformed manifests, and incompatible versions are rejected with no automatic migration.

## Stash cache protection

- A server's `.mcpm/stash/blob` holds content required by its snapshots. Do not manage it manually; deleting or changing content can make stashes unusable.
- `init`, `import`, `refresh meta/ident`, `remove`, `rebuild-index`, and `verify --autoremove` refuse a recognized stash cache before execution, even for empty selections or harmless reuse (`stdout` stays 0 bytes, error on `stderr`, exit status `1`).
- `list`, `info`, ordinary `verify`, and exports to paths outside stash caches remain available. Exporting into another server's stash cache is also refused before any export in that command.
- `--no-protect-stash` explicitly bypasses this guard. It can appear before or after the subcommand. Ordinary cache validation and export restrictions still apply.
- `remove --all` requires interactive `[y/N]` confirmation on `stderr` in `Console (Interactive)` mode (declining deletes nothing and exits `0`); non-interactive `Console (Plain)` and `--json` fail immediately with exit status `1` unless `--yes` is passed. `--yes` does not bypass stash protection.

## Inputs and columns

- `info`, `verify`, `refresh`, and `remove` append redirected stdin after arguments, one complete HASH per nonblank line. Duplicates are processed once in first-seen order; at least one combined HASH is required unless `--all` is used.
- `info`, `verify`, `refresh`, and `remove` accept `--all` to select the complete inventory in BLAKE3 order, including orphan metadata and invalid content types. It conflicts with HASH arguments and nonblank stdin. Empty inventory succeeds.
- With `--all`, `refresh` and `verify` process up to `--parallelism COUNT` entries concurrently (default `10`; `1` is sequential). Explicit HASH inputs remain sequential. Results retain selection order (`--all` uses BLAKE3 order).
- Place `refresh` HASH arguments before `meta` or `ident`.
- Only TSV-capable subcommands (`list`, `info`, `verify`) expose `-H`/`--headers`, `--columns`, and `--column` under `Output options`.
- For `list` and `info`, combine `--columns A,B`, repeated `--column A`, and `-C BFSHTM`; explicit selections replace defaults. `list` defaults to `blake3` only (`--details` selects all 6 columns); `info` defaults to all 6 columns.
- Write and maintenance subcommands (`init`, `import`, `refresh`, `export`, `remove`, `rebuild-index`) do not support TSV and do not expose `-H`/`--headers`, `--columns`, or `--column`.

| Column | Letter | Meaning |
| --- | --- | --- |
| `blake3` | `B` | Complete 64-character lowercase hexadecimal BLAKE3 content ID |
| `file` | `F` | Cached content path on the target host, not the original import filename |
| `size` | `S` | Actual content size in bytes (empty in TSV when no regular file exists) |
| `sha256` | `H` | SHA-256 from valid `meta`, empty when absent; never calculated on demand |
| `status` | `T` | Content structure state (`available`, `not_found`, or `unavailable`); Console also shows the reason when unavailable |
| `metadatas` | `M` | TSV: comma-separated metadata names (no decoding); Console and JSON (when selected): states and decoded details for known names |

Content `available` means a regular content file exists; `not_found` means no content file exists. Use `verify` to establish full content identity. `meta` and `ident` report independent states, and missing/corrupt metadata does not fail content verification. `--structure-only` checks regular-file presence only and cannot detect same-size content corruption.

## Verification

- Default output includes only failed entries (`unavailable` or `not_found`); `--details` includes `available` entries across `Console`, `TSV`, and `JSON`, preserving selection order.
- Verification continues after individual errors. When any verification failure occurs, the full report is still written to `stdout` and the process exits with status `1` (including failures removed by `--autoremove`).
- `--autoremove` removes each failed entry's content and associated metadata while leaving valid entries, exported copies, and external hard links intact.
- Progress bars follow Policy B (shown on terminal `stderr` in `Console` mode or implicit redirected `TSV`; disabled for explicit `--tsv`, all `JSON` modes, redirected `stderr`, or `TERM=dumb`).
- In `Console` mode, entries and trailing summary statistics (`Verification: ...` / `Autoremove: ...`) are written to `stdout`, with per-item error chains also reported to `stderr`. In `TSV` mode, `stdout` emits pure TSV rows while summary statistics and per-item errors go to `stderr`. In `JSON` mode, `stderr` stays 0 bytes even on item failures and all counts/errors are contained in the `stdout` JSON object.

## Refresh

- In `Console` mode (both TTY `Interactive` and non-TTY `Plain`), `short` output (`<blake3>  <status>`) is used when more than 3 entries are selected (configurable via `cache_refresh_short_threshold` in `frontend/cli.toml`), and `details` otherwise; override with `--short` or `--details`.
- Both `Interactive` and `Plain` `Console` always emit a trailing summary line (`Refresh (meta): ...` / `Refresh (ident): ...`), including for empty `--all` selections.
- `meta` defaults to `forge`, `fabric`, `neoforge`; select subsets with `--loaders` / `--loader` and force recomputation with `--force`.
- `ident` defaults to `modrinth`, `curseforge`; select subsets with `--sources` / `--source` (`curseforge@KEY` uses the official API; API keys are redacted from output). Only verified unique positive matches persist; `--force` skips reuse.
- A failed entry stops starting new entries beyond it; in-flight work finishes and completed writes remain without batch rollback. When any entry fails, `JSON` emits the complete report on `stdout` with 0 bytes on `stderr` and exits `1`; `Console` writes error chains to `stderr`, prints entries and summary on `stdout`, and exits `1`.

## Transfer strategies

- `import` and `export` process inputs in order and stop at the first failure while keeping completed writes.
- `--mode copy` is the default; `hard-link` requires links; `prefer-hard-link` falls back only for filesystem capability failures.
- Hard links share content and write protection. `export` never overwrites or creates parents; removing cache entries leaves exported copies and hard links intact.
- On mid-stream failure, `Console` keeps previously flushed receipts on `stdout` and writes the error to `stderr` (exit `1`); `JSON` leaves `stdout` empty (0 bytes) and emits a single-line `{"error": ...}` JSON object on `stderr` (exit `1`), while completed writes remain on disk.

## Output modes

See [README](../README.md) for global `Output options`, the mode priority chain, and error formatting.

| Subcommand | Supported modes | Terminal default (TTY) | Redirected default (non-TTY) | Affected by `cli.toml` `non_tty_format` | JSON top-level shape |
| --- | --- | --- | --- | --- | --- |
| `cache init` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `cache import` | `console`, `json` | `console` | `console` (Plain) | No | Array |
| `cache list` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Array |
| `cache info` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Array |
| `cache refresh meta` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `cache refresh ident` | `console`, `json` | `console` | `console` (Plain) | No | Object |
| `cache verify` | `console`, `tsv`, `json` | `console` | `tsv` | Yes | Object |
| `cache export` | `console`, `json` | `console` | `console` (Plain) | No | Array |
| `cache remove` | `console`, `json` | `console` | `console` (Plain) | No | Array |
| `cache rebuild-index` | `console`, `json` | `console` | `console` (Plain) | No | Object |

- Requesting `--tui` on any `cache` subcommand, or requesting `--tsv` (or `MCPM_FORMAT=tsv`) on any of the 6 write/maintenance commands (`init`, `import`, `refresh`, `export`, `remove`, `rebuild-index`), fails immediately before connecting to the host with exit status `2`.
- **Exit codes**: `0` on full success (including empty `--all` selections and cancelled interactive confirmations); `1` on runtime/I/O/SSH/stash-protection errors or when `verify` / `refresh` has any failed entry; `2` on CLI syntax, conflicting flags, or unsupported format errors.

### Console

- **`Interactive` (TTY)**: theme colors, semantic loader/source colors, Policy B progress bar on `stderr` for `verify`, and interactive confirmations for `list` (> 80 entries) and `remove --all`.
- **`Plain` (non-TTY)**: strictly ANSI-free, no progress bars, no interactive prompts (`list` outputs all entries without prompting; `remove --all` requires `--yes`), and never truncates 64-character BLAKE3/SHA-256 digests, full file paths, or error reasons.
- `list` prints one line per entry for a single column (omitting decorative column headers in `Plain` mode), or blank-line-separated field groups for multiple columns.
- `info` prints labeled fields with decoded `meta` / `ident` details; write/maintenance commands flush single-line receipts or refresh summaries as items complete.

### TSV

Only `list`, `info`, and `verify` support TSV and expose `-H`/`--headers`, `--columns`, and `--column` under `Output options` (`list` and `info` also accept `-C <BFSHTM>`). Passing `-H`/`--headers` writes a header row first even when 0 data rows are emitted. Absent values are empty strings, and `\`, `\t`, `\n`, and `\r` are backslash-escaped:

| Subcommand | Default columns | All available columns (canonical order & `-H` headers) | Notes |
| --- | --- | --- | --- |
| `list` | `blake3` (`--details` = all 6) | `blake3`, `file`, `size`, `sha256`, `status`, `metadatas` | `-C <BFSHTM>`; `metadatas` is comma-separated names |
| `info` | All 6 columns | `blake3`, `file`, `size`, `sha256`, `status`, `metadatas` | `-C <BFSHTM>`; `metadatas` is comma-separated names |
| `verify` | `blake3`, `status`, `reason` | `blake3`, `status`, `reason`, `removal` | Failed entries only unless `--details`; `reason` holds the single-line error chain (empty for `available`); `removal` is `removed` / `absent` / `failed` / empty; summary and per-item errors go to `stderr` |

### JSON

Top-level shapes and fixed `snake_case` fields under `--json` (`null` for absent optionals):

1. **`cache init`** — top-level **Object**: `directory` (`string`), `version` (`number`, currently `3`).
   ```json
   {"directory":"/home/user/.mcpm/cache/mods","version":3}
   ```

2. **`cache import`** — top-level **Array** of objects with `blake3` (`string`), `file` (`string`, cached object path on target host), `published` (`boolean`), `method` (`"copy" | "hard_link" | null`, `null` when reused without transfer).
   ```json
   [{"blake3":"2cf24dba...","file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","published":true,"method":"hard_link"}]
   ```

3. **`cache list` and `cache info`** — top-level **Array** (`[]` when empty), each object containing:
   - `blake3` (`string`), `file` (`string`), `size` (`number | null`), `sha256` (`string | null`), `status` (`"available" | "not_found" | "unavailable"`), `reason` (`string | null`)
   - `metadata_names` (`string[]`): always populated with present metadata names
   - `metadatas` (`array | null`): `null` in `cache list --json` unless `--details` or the `metadatas` column is selected; when decoded (`cache list --details --json` or `cache info --json`), an array (`[]` when empty) of tagged objects with `kind`:
     - `"meta"`: `name`, `state` (`{status, reason}`), `identifications` (map of loader ID to recursive `{loader, mods, nested}` or `null`)
     - `"ident"`: `name`, `state` (`{status, reason}`), `matches` (map of source ID to `FileMatch`)
     - `"other"`: `name`
   ```json
   [{"blake3":"2cf24dba...","file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","size":1048576,"sha256":null,"status":"available","reason":null,"metadata_names":["ident","meta"],"metadatas":null}]
   ```

4. **`cache verify`** — top-level **Object** (on item failure, still emits the full object on `stdout`, keeps `stderr` at 0 bytes, and exits with status `1`):
   - `ok` (`boolean`), `structure_only` (`boolean`), `autoremove` (`boolean`)
   - `summary` (`object`): `checked`, `available`, `failed` (`number`), and `removal` (`{removed, absent, failed}` when `--autoremove` is set, otherwise `null`)
   - `entries` (`array`): failed items only by default (or all items with `--details`); each item has `blake3` (`string`), `status` (`"available" | "not_found" | "unavailable"`), `error` (`string | null`), and `removal` (`{status: "removed" | "absent" | "failed", error: string | null}` or `null`).
   ```json
   {"ok":true,"structure_only":false,"autoremove":false,"summary":{"checked":12,"available":12,"failed":0,"removal":null},"entries":[]}
   ```

5. **`cache export`** — top-level **Array** of objects with `blake3` (`string`), `destination` (`string`), `method` (`"copy" | "hard_link"`).
   ```json
   [{"blake3":"2cf24dba...","destination":"./restored.jar","method":"copy"}]
   ```

6. **`cache remove`** — top-level **Array** (`[]` for empty `--all --yes`) of objects with `blake3` (`string`), `removed` (`boolean`).
   ```json
   [{"blake3":"2cf24dba...","removed":true}]
   ```

7. **`cache rebuild-index`** — top-level **Object**: `indexed` (`number`).
   ```json
   {"indexed":42}
   ```

8. **`cache refresh meta`** — top-level **Object** (on item failure, emits full report on `stdout`, keeps `stderr` at 0 bytes, and exits with status `1`):
   - `kind` (`"meta"`), `loaders` (`string[]`), `force` (`boolean`)
   - `summary` (`object`): `total`, `succeeded`, `failed` (`number`; `succeeded + failed <= total` on early stop)
   - `entries` (`array`): each item has `blake3`, `status` (`"success" | "failed"`), `content` (`{file, status, reason, size} | null`), `digest` (`{size, sha256, metadata_version, identifications} | null`), and `error` (`ErrorJson | null`).
   ```json
   {"kind":"meta","loaders":["fabric","forge","neoforge"],"force":false,"summary":{"total":1,"succeeded":1,"failed":0},"entries":[{"blake3":"2cf24dba...","status":"success","content":{"file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","status":"available","reason":null,"size":1048576},"digest":{"size":1048576,"sha256":"9f86d081...","metadata_version":1,"identifications":{"fabric":{"loader":"fabric","mods":[{"name":"Sodium","modid":"sodium","version":"0.6.0","dependencies":[]}],"nested":[]},"forge":null,"neoforge":null}},"error":null}]}
   ```

9. **`cache refresh ident`** — top-level **Object** (on item failure, emits full report on `stdout`, keeps `stderr` at 0 bytes, and exits with status `1`):
   - `kind` (`"ident"`), `sources` (`string[]`, sanitized source IDs without API keys), `force` (`boolean`)
   - `summary` (`object`): `total`, `succeeded`, `partial_failed`, `failed`, `preparation_failed`, `publication_failed` (`number`)
   - `entries` (`array`): each item has `blake3`, `overall_status` (`"success" | "partial_failed" | "failed"`), `identification_status` (`"success" | "partial_failed" | "failed" | null`), `sources` (`[{source, status, origin, file, error}]`), `publication_errors` (`[{source, error}]`), `stored` (`{content, metadata_path, state, matches} | null`), and `error` (`ErrorJson | null`).
   ```json
   {"kind":"ident","sources":["modrinth","curseforge"],"force":false,"summary":{"total":1,"succeeded":1,"partial_failed":0,"failed":0,"preparation_failed":0,"publication_failed":0},"entries":[{"blake3":"2cf24dba...","overall_status":"success","identification_status":"success","sources":[{"source":"modrinth","status":"matched","origin":"cache","file":{"source":"modrinth","project_id":"AANobbMI","file_id":"yaoBL9D9","filename":"sodium-fabric-0.6.0.jar","size":1048576,"role":"primary","hashes":[{"algorithm":"sha1","value":"a9993e36..."}]},"error":null}],"publication_errors":[],"stored":{"content":{"file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","status":"available","reason":null,"size":1048576},"metadata_path":"/home/user/.mcpm/cache/mods/meta/2c/2cf24dba.../ident","state":{"status":"available","reason":null},"matches":{"modrinth":{"source":"modrinth","project_id":"AANobbMI","file_id":"yaoBL9D9","filename":"sodium-fabric-0.6.0.jar","size":1048576,"role":"primary","hashes":[{"algorithm":"sha1","value":"a9993e36..."}]}}},"error":null}]}
   ```

## Concurrency

- Published content is immutable; metadata publishes complete snapshots atomically.
- Concurrent updates may overwrite earlier results with no batch transaction; orphan metadata can be inspected/removed but not reused.
- The imohash index selects candidates only and can be rebuilt at any time with `rebuild-index`.

[Command reference](README.md) · [中文](../../docs-zh/legacy/cache.md)
