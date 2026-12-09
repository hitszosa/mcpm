# Dependency check (`mcpm-tools mods check`)

Statically verify mod dependencies in a directory, detecting missing dependencies, incompatible versions, declared conflicts, duplicate top-level mods, and unrecognized archives, reporting health through the exit code. To automatically inherit a registered server's loader and runtime environment, see [`mcpm mods check`](../server/mods/check.md).

[简体中文](../../docs-zh/mods/check.md)

---

## `mcpm-tools mods check`

Scan mod files in the target directory and perform a static dependency health check, suitable for pre-launch troubleshooting or automated validation.

```text
mcpm-tools mods check [OPTIONS] [DIR]
```

### Options

| Option | Description |
| --- | --- |
| `[DIR]` | Directory containing mod files; defaults to `.`; scans only the top level |
| `-l`, `--loader <LOADER>` | Restrict loaders used for identification (`forge`, `neoforge`, `fabric`); comma-separated or repeatable |
| `-L`, `--loaders <LOADERS>` | Comma-separated loader list merged with `--loader` |
| `--external <LOADER:MODID[:VERSION]>` | Declare an external runtime component (for example `fabric:minecraft:1.21.1`); repeatable; omitting version matches by identifier |
| `--include-disabled` | Include `.jar.disabled` files in the check; by default only enabled `.jar` files are checked |
| `--allow-incomplete` | Treat unrecognized archives as warnings without causing a non-zero exit code |
| `-p`, `--parallelism <COUNT>` | Maximum mod files identified concurrently (positive integer) |
| `--no-cache` | Skip read-only cache lookups and parse files directly; mutually exclusive with `--cache-dir` |
| `--cache-dir <PATH>` | Use an initialized custom cache directory instead of `~/.mcpm/cache/mods` |
| `-H`, `--headers` | Print the column header line first in **TSV** mode |
| `--columns <COLUMNS>` | Comma-separated **TSV** columns merged with `--column` |
| `--column <COLUMN>` | Select a single **TSV** column; repeatable |

See [README](../README.md) for global options.

### Examples

```sh
# Check a Fabric mod directory with an explicit Minecraft runtime version
mcpm-tools mods check ./mods --loader fabric --external fabric:minecraft:1.21.1

# Include disabled archives and cap concurrency
mcpm-tools mods check ./mods -l neoforge --include-disabled -p 4

# Return exit code 0 even when unrecognized archives are present
mcpm-tools mods check ./mods --allow-incomplete

# Output detected issues as TSV with headers
mcpm-tools mods check ./mods -l fabric --tsv -H

# Output a structured JSON report
mcpm-tools mods check ./mods -l fabric --json

# Run the check on a remote host over SSH
mcpm-tools --ssh 'ssh user@host' mods check /srv/pack/mods -l fabric
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Default on terminals, `--console` | Issue tree when problems are found, or a single status line when checks pass |
| `tsv` | Default when redirected (subject to `non_tty_format`), `--tsv` | 7-column TSV with one row per issue; 0 data rows when checks pass |
| `json` | `--json` / `--format json` | Single JSON report object |

### Output format

#### Console

When all checks pass:

```text
Check passed. No problems found.
```

When issues are found, prints an indented issue tree on `stdout` and a one-line failure summary on `stderr`; in redirected output, evaluated candidates carry `[matched]`, `[unmatched]`, or `[unknown]` markers:

```text
[fabric:iris]@1.8.0
└─── (required)[sodium] [no candidate] >=0.6.0
```

#### TSV

7 columns total, all included by default and filterable via `--columns` / `--column`:

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
missing_dependency	fabric	sodium	iris	required	>=0.6.0	missing
duplicate_primary	fabric	isolated				duplicate_primary:2
```

| Column | Description |
| --- | --- |
| `issue_kind` | Issue kind: `duplicate_primary` / `missing_dependency` / `incompatible_version` / `unverified_dependency` / `conflict_detected` / `unverified_conflict` |
| `loader` | Loader ID |
| `modid` | Target mod ID (or the duplicated mod ID for `duplicate_primary`) |
| `declared_by` | Declaring mod ID; empty string for `duplicate_primary` |
| `relation_kind` | Relation kind (`required` / `breaks` / `conflicts`); empty string for `duplicate_primary` |
| `version_req` | Formatted version constraint; empty string for `duplicate_primary` |
| `candidate_state` | Candidate state: `missing`, `duplicate_primary:<count>`, `unmatched:<count>`, `matched:<count>`, or `unknown:<count>` |

#### JSON

Schema (`VersionConstraint` is defined in [`mods info`](info.md#json)):

```ts
type CheckOutput = {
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

- **Check scope**: Reports missing, incompatible, or unverified `required` dependencies, matched or unverified `breaks` and `conflicts` declarations, and `duplicate_primary` when multiple top-level declarations share the same `(loader, modid)` (nested mods and `--external` components do not count as duplicate top-level mods). `optional`, `recommended`, and `suggested` relations do not cause failure. A dependency target is satisfied as long as at least one candidate satisfies the constraint.
- **Exit codes**: Returns `0` when no issues exist and all scanned files are identified (or `--allow-incomplete` is set); prints the complete report to `stdout` and exits with code `1` when issues or disallowed identification failures exist; returns `2` for invalid arguments or unsupported output modes.
