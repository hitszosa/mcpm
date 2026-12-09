# File digests (`mcpm-tools mods digest`)

Compute file size, SHA-1, and optional CurseForge-compatible Murmur2 fingerprints directly for one or more literal files on the local machine or an `--ssh` remote host. To select files by mod ID or name inside a registered server, see [`mcpm mods digest`](../server/mods/digest.md).

[简体中文](../../docs-zh/mods/digest.md)

---

## `mcpm-tools mods digest`

Read files by literal path and compute byte size and content digests offline.

```text
mcpm-tools mods digest [OPTIONS] [FILE]...
```

### Options

| Option | Description |
| --- | --- |
| `[FILE]...` | Literal file paths; redirected stdin appends one path per non-empty line; at least one file is required |
| `--murmur2` | Also compute the CurseForge-compatible Murmur2 fingerprint |
| `-p`, `--parallelism <COUNT>` | Maximum unique files hashed concurrently; defaults to `10`; set `1` for sequential processing |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` | Comma-separated **TSV** columns merged with `--column` |
| `--column <COLUMN>` | Select a single **TSV** column; repeatable |

See [README](../README.md) for global options.

### Examples

```sh
# Compute size and SHA-1 for a single mod file
mcpm-tools mods digest ./mods/sodium.jar

# Include CurseForge Murmur2 fingerprints and print TSV with headers
mcpm-tools mods digest ./mods/*.jar --murmur2 --tsv -H

# Pass file paths via stdin and output JSON
printf '%s\n' ./mods/sodium.jar ./mods/lithium.jar | mcpm-tools mods digest --murmur2 --json

# Compute digests directly on a remote host
mcpm-tools --ssh 'ssh user@host' mods digest /srv/mods/create.jar --murmur2
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Per-file blocks showing path, size, SHA-1, and optional Murmur2 |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 4-column tab-separated rows supporting `-H` and `--columns` / `--column` |
| `json` | `--json` / `--format json` | JSON array in input order |

### Output format

#### Console

Outputs one field block per file in input order, separated by blank lines; unreadable files display an `Error:` line:

```text
File: ./mods/sodium.jar
  Size: 1.00MiB (1048576 bytes)
  SHA-1: a9993e364706816aba3e25717850c26c9cd0d89d
  Murmur2: 2587093961

File: ./mods/missing.jar
  Error: failed to open local file "missing.jar"
```

#### TSV

Outputs all 4 columns by default; `murmur2` when omitted and fields for failed files are empty strings:

```text
file	size	sha1	murmur2
./mods/sodium.jar	1048576	a9993e364706816aba3e25717850c26c9cd0d89d	2587093961
./mods/missing.jar			
```

| Column | Default | Description |
| --- | --- | --- |
| `file` | Yes | Input file path |
| `size` | Yes | File size in bytes (integer); empty string on failure |
| `sha1` | Yes | Lowercase 40-character hexadecimal SHA-1; empty string on failure |
| `murmur2` | Yes | CurseForge-compatible unsigned 32-bit Murmur2 fingerprint; empty string when `--murmur2` is omitted or on failure |

#### JSON

Schema:

```ts
type DigestOutput = DigestItem[];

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
    "file": "./mods/sodium.jar",
    "size": 1048576,
    "sha1": "a9993e364706816aba3e25717850c26c9cd0d89d",
    "murmur2": 2587093961,
    "error": null
  },
  {
    "file": "./mods/missing.jar",
    "size": null,
    "sha1": null,
    "murmur2": null,
    "error": "failed to open local file \"missing.jar\""
  }
]
```

### Notes

- **Literal paths and duplicates**: Paths are interpreted literally, preserving whitespace without quote parsing. Duplicate paths reuse the computed digest while preserving each original output position.
- **Per-file failures**: Unreadable files do not halt remaining inputs; full output is emitted and the command exits with code `1`. In JSON mode, per-file failures are recorded in each element's `error` field.
