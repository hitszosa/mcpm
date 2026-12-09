# Server file digests (`mcpm mods digest`)

Compute file size, SHA-1, and optional CurseForge-compatible Murmur2 fingerprints for selected outer mod archives in a registered server's `mods/` directory. To hash arbitrary literal paths directly, see [`mcpm-tools mods digest`](../../mods/digest.md).

[简体中文](../../../docs-zh/server/mods/digest.md)

---

## `mcpm mods digest`

Select outer archives in the server's `mods/` directory by filename, mod ID, display name, or `-a` / `--all`, and output file sizes and content digests.

```text
mcpm mods digest [OPTIONS] [INPUT]...
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `[INPUT]...` | Target mod queries matched in order by filename, exact mod ID, and exact display name; redirected stdin appends one item per line |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | Match by path relative to `mods/` (accepts a `mods/` prefix), exact mod ID, or exact display name; repeatable |
| `-a`, `--all` | Select all `.jar` and `.jar.disabled` files in the server's `mods/` directory; mutually exclusive with explicit queries |
| `--input <TYPE>` | Controls how each stdin line is interpreted: `unspecified` (default), `file`, `modid`, or `name` |
| `--murmur2` | Also compute the CurseForge-compatible Murmur2 fingerprint |
| `-p`, `--parallelism <COUNT>` | Maximum files indexed and hashed concurrently; defaults to `10` |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns (comma-separated or repeatable) |

See [README](../../README.md) for global options.

### Examples

```sh
# Compute size, SHA-1, and Murmur2 fingerprint by mod query
mcpm mods digest -s ./server create --murmur2

# Hash all server mods and output TSV with headers
mcpm mods digest -s ./server -a --tsv -H -p 4

# Hash all server mods and output JSON
mcpm mods digest -s ./server -a --murmur2 --json

# Hash mods selected by mod ID via stdin
printf '%s\n' create jei | mcpm mods digest -s ./server --input modid
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Per-file blocks showing path, size, SHA-1, and optional Murmur2 |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 4-column tab-separated rows supporting `-H` and column selection |
| `json` | `--json` / `--format json` | JSON array in selection order |

### Output format

#### Console

```text
File: mods/sodium.jar
  Size: 512.00KiB (524288 bytes)
  SHA-1: 0123456789abcdef0123456789abcdef01234567
  Murmur2: 1234567890
```

#### TSV

Outputs all 4 columns by default (`file`, `size`, `sha1`, `murmur2`); omitted `--murmur2` values and failed fields appear as empty strings:

```text
file	size	sha1	murmur2
mods/sodium.jar	524288	0123456789abcdef0123456789abcdef01234567	1234567890
```

| Column | Default | Description |
| --- | --- | --- |
| `file` | Yes | File path |
| `size` | Yes | File size in bytes (integer); empty string on failure |
| `sha1` | Yes | Lowercase 40-character hexadecimal SHA-1; empty string on failure |
| `murmur2` | Yes | CurseForge-compatible Murmur2 fingerprint; empty string when `--murmur2` is omitted or on failure |

#### JSON

Schema:

```ts
type ServerModsDigestOutput = DigestItem[];

type DigestItem = {
  file: string;
  size: number | null;
  sha1: string | null;
  murmur2: number | null;
  error: string | null;
};
```

Example:

```json
[
  {
    "file": "mods/sodium.jar",
    "size": 524288,
    "sha1": "0123456789abcdef0123456789abcdef01234567",
    "murmur2": 1234567890,
    "error": null
  }
]
```

### Notes

- **Metadata bypass and deduplication**: Selecting via `--file` or `-a` / `--all` skips mod metadata parsing so corrupted or unrecognized archives can still be hashed; `--modid` and `--name` index files using the server's declared loader. Repeated matches resolving to the same outer physical file appear once in first-selected order.
- **Partial failures**: Unreadable files do not stop remaining hashes and exit with code `1`. In JSON mode, per-file read failures populate the element's `error` field, while server selection errors (such as an unmatched `--modid`) emit a JSON error object on `stderr`.
