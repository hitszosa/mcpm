# Installation validation (`mcpm debug validate`)

[简体中文](../../docs-zh/debug/validate.md)

## `mcpm debug validate`

Verify against `manifest.json` in the current release installation directory that the running executable is listed in the manifest and that every manifest entry matches its expected file type and SHA-256 digest.

```text
mcpm debug validate [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `--exact` | Also check `<installation>/bin/` for extra entries not listed in `manifest.json` |
| `-H`, `--headers` | Print the column header row as the first line in **TSV** mode |
| `--columns <COLS>` | Select **TSV** output columns (comma-separated); combinable with `--column` |
| `--column <COL>` | Select a single **TSV** output column; repeatable |

See [Overview](../README.md) for global options.

### Examples

```sh
# Verify all files listed in manifest.json for the current installation
mcpm debug validate

# Perform strict validation, also checking bin/ for unlisted entries
mcpm debug validate --exact

# Output validation results as TSV with headers
mcpm debug validate --tsv --headers

# Output only the file path and validation status columns
mcpm debug validate --tsv -H --columns file,status

# Output the full validation report as JSON
mcpm debug validate --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, `--console` | Prints per-file validation status followed by a final summary |
| `tsv` | Redirect default (configurable via `non_tty_format`), `--tsv` | Outputs a tab-separated validation table supporting `-H` and `--columns` |
| `json` | `--json` / `--format json` | Outputs a single JSON object containing the installation root, counts, extra entries, and per-file results |

### Output format

#### Console

In a terminal when validation succeeds:

```text
ok bin/mcpm
ok bin/mcpm-tools
ok bin/kaccod
Validated 3 files in /opt/mcpm.
```

In a terminal when validation reports failures or `--exact` finds extra entries:

```text
ok bin/mcpm
failed bin/mcpm-tools: could not validate /opt/mcpm/bin/mcpm-tools: sha256 mismatch
extra bin/stray: bin entry is not listed in manifest.json: bin/stray
Validation failed: 1 failed, 1 extra in /opt/mcpm.
```

When redirected (non-terminal) with explicit `--console`:

```text
ok bin/mcpm
ok bin/mcpm-tools
ok bin/kaccod
summary: valid=true root=/opt/mcpm exact=false checked=3 failed=0 extra=0
```

#### TSV

All 4 available columns (all included by default):

```text
file	status	sha256	error
bin/mcpm	ok	e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855	
bin/mcpm-tools	failed	8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4	could not validate /opt/mcpm/bin/mcpm-tools: sha256 mismatch
bin/stray	extra		bin entry is not listed in manifest.json: bin/stray
```

| Column | Description |
| --- | --- |
| `file` | Path relative to the installation root (such as `bin/mcpm`) |
| `status` | Validation status: `ok`, `failed`, or `extra` (present when `--exact` detects an unlisted entry) |
| `sha256` | Expected SHA-256 digest from the manifest (empty for `extra` rows) |
| `error` | Error message for failed or extra entries (empty when valid) |

#### JSON

Schema:

```ts
type ValidateOutput = {
  valid: boolean;
  root: string;
  exact: boolean;
  checked: number;
  failed: number;
  extra: string[];
  files: {
    path: string;
    sha256: string;
    status: "ok" | "failed";
    error: string | null;
  }[];
};
```

Example:

```json
{
  "valid": true,
  "root": "/opt/mcpm",
  "exact": false,
  "checked": 3,
  "failed": 0,
  "extra": [],
  "files": [
    {
      "path": "bin/mcpm",
      "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
      "status": "ok",
      "error": null
    },
    {
      "path": "bin/mcpm-tools",
      "sha256": "8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4",
      "status": "ok",
      "error": null
    },
    {
      "path": "bin/kaccod",
      "sha256": "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
      "status": "ok",
      "error": null
    }
  ]
}
```

### Notes

- **Standard release layout**: requires the running executable to be located at `<installation>/bin/<executable>` with `<installation>/manifest.json` present as a regular file (`format = 1`). Running from a source build directory or non-standard layout outputs an error and exits with code `1`.
- **File type check**: every path listed in the manifest must be a regular file (symbolic links and directories fail validation).
- **Validation failure exit code**: when the manifest is parsed successfully but one or more files fail validation or `--exact` detects unlisted entries, the complete report is still written to `stdout` (with empty `stderr`) and the command exits with code `1`; when all checks pass, it exits with code `0`.
- **Local execution**: this command runs locally only; passing `--ssh` returns an error with exit code `1`.
