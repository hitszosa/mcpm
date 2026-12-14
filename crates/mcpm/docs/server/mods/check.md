# Server dependency check (`mcpm mods check`)

Statically verify mod dependency health in a registered server's `mods/` directory using the server's declared loader and runtime components, detecting missing dependencies, incompatible versions, conflicts, duplicate top-level mods, and unrecognized archives. For standalone directories, see [`mcpm-tools mods check`](../../mods/check.md).

[简体中文](../../../docs-zh/server/mods/check.md)

---

## `mcpm mods check`

Perform a static dependency health check on a registered server and report the result via the exit code.

```text
mcpm mods check [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace; defaults to `.` |
| `--external <LOADER:MODID[:VERSION]>` | Append extra external runtime components; repeatable; merged with components injected from the server |
| `--include-disabled` | Include `.jar.disabled` files in the check; by default only enabled `.jar` files are checked |
| `--allow-incomplete` | Treat unrecognized archives as warnings without causing a non-zero exit code |
| `-p`, `--parallelism <COUNT>` | Maximum mod files identified concurrently (positive integer) |
| `--no-cache` | Skip read-only cache lookups and parse files directly |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` / `--column <COLUMN>` | Select **TSV** columns (comma-separated or repeatable) |

See [README](../../README.md) for global options.

### Examples

```sh
# Check mod dependency health for a server
mcpm mods check -s ./server

# Include disabled archives and bypass cache
mcpm mods check -s ./server --include-disabled --no-cache -p 4

# Output detected issues as TSV with headers
mcpm mods check -s ./server --tsv -H

# Output a structured JSON report
mcpm mods check -s ./server --json

# Check a remote server over SSH
mcpm --ssh 'ssh user@host' mods check -s /srv/minecraft
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Issue tree when problems are found, or a single status line when checks pass |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 7-column TSV with one row per issue; 0 data rows when checks pass |
| `json` | `--json` / `--format json` | Single JSON report object |

### Output format

#### Console

```text
Check passed. No problems found.
```

When issues are found, prints an indented issue tree on `stdout` and a one-line failure summary on `stderr`.

#### TSV

7 columns total, all printed by default:

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
missing_dependency	fabric	fabric-api	sodium	required	>=0.100.0	missing
```

| Column | Description |
| --- | --- |
| `issue_kind` | `duplicate_primary` / `missing_dependency` / `incompatible_version` / `unverified_dependency` / `conflict_detected` / `unverified_conflict` |
| `loader` | Loader ID |
| `modid` | Target mod ID |
| `declared_by` | Declaring mod ID; empty string for `duplicate_primary` |
| `relation_kind` | `required` / `breaks` / `conflicts`; empty string for `duplicate_primary` |
| `version_req` | Formatted version constraint; empty string for `duplicate_primary` |
| `candidate_state` | `missing`, `duplicate_primary:<count>`, `unmatched:<count>`, `matched:<count>`, or `unknown:<count>` |

#### JSON

Schema (`VersionConstraint` is defined in [`mcpm-tools mods info`](../../mods/info.md#json)):

```ts
type ServerModsCheckOutput = {
  passed: boolean;
  allow_incomplete: boolean;
  identification_failures: number;
  issues: Problem[];
};

type Problem = {
  kind:
    | "duplicate_primary"
    | "missing_dependency"
    | "incompatible_version"
    | "unverified_dependency"
    | "conflict_detected"
    | "unverified_conflict";
  loader: string;
  modid: string;
  declared_by: string | null;
  relation_kind:
    | "required"
    | "optional"
    | "recommended"
    | "suggested"
    | "breaks"
    | "conflicts"
    | null;
  version_requirement: VersionConstraint | null;
  candidate_state:
    | { kind: "missing" }
    | { kind: "primary_duplicates"; count: number }
    | { kind: "unmatched"; candidates: number }
    | { kind: "matched"; candidates: number }
    | { kind: "unknown"; candidates: number };
};
```

Example:

```json
{
  "passed": false,
  "allow_incomplete": false,
  "identification_failures": 0,
  "issues": [
    {
      "kind": "missing_dependency",
      "loader": "fabric",
      "modid": "fabric-api",
      "declared_by": "sodium",
      "relation_kind": "required",
      "version_requirement": {
        "type": "compare",
        "value": {
          "operator": "greater_or_equal",
          "version": "0.100.0"
        }
      },
      "candidate_state": {
        "kind": "missing"
      }
    }
  ]
}
```

### Notes

- **Automatic environment injection**: Automatically selects the registered server's declared loader and injects its Minecraft and loader runtime components without needing manual `--external` flags.
- **Exit codes**: Returns `0` when no issues exist and all scanned files are identified (or `--allow-incomplete` is set); prints the full report and exits with code `1` when issues or disallowed identification failures exist.
