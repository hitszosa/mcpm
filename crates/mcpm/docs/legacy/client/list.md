> Not yet migrated to the new documentation structure. This is retained legacy documentation; migrated commands are documented outside legacy/.

# `mcpmc list`

List local Minecraft client profiles and their declared mod loader versions.

```sh
mcpmc list [PATH]
mcpmc list "$HOME/Downloads/.minecraft"
mcpmc list -C NSL
mcpmc list --tsv -H --columns name,loaders .minecraft > clients.tsv
mcpmc list --json .minecraft
```

## Behavior

`PATH` is the Minecraft root containing `versions/`. When omitted, the last ancestor directory named exactly `.minecraft` in the current path is selected; if there is none, the current directory is used. In `Console` mode, an inferred root is reported on `stderr` with a reminder to use `mcpmc list .` to force the current directory. Explicit paths and `TSV` / `JSON` modes suppress that hint.

Every version subdirectory is loaded in name order. Missing or invalid version JSON, missing parents, and inheritance cycles appear as `broken` entries with their error chain. Other profiles remain visible. No files are modified.

`normal` means the version metadata loaded successfully. Supported loaders are Fabric, Forge, and NeoForge, recognized using HMCL-compatible library, argument, and patch rules. Profiles without a recognized supported loader show `vanilla` or `unrecognized` according to the main-class heuristic. Neither label verifies that the profile is launchable or that its dependencies are downloaded.

Empty results and lists containing `broken` profiles exit with status `0`. Root or scan errors, output errors, or loader inspection failures exit with status `1`. Loader inspection failures appear as `failed` entries; other rows are retained.

## Output modes

See [README](../../README.md) for global `Output options`, the priority chain, and error formatting.

- **Supported modes**: `console`, `tsv`, `json`
- **Defaults**: `console` on a terminal (TTY); `tsv` when `stdout` is redirected (non-TTY; affected by `cli.toml` `[output] non_tty_format`). Explicitly requesting `--tui` exits immediately with status `2`.
- **Console**:
  - **`Interactive` (TTY)**: indented colored cards with muted index, primary-styled name, status badge (`[normal]` green, `[broken]` red, `[failed]` yellow), and configured loader colors (`Loader:` / `Reason:` / `Error:`, wrapped to terminal width). Passing `-C`, `--columns`, or `--column` renders colored compact lines. `NO_COLOR` disables colors.
  - **`Plain` (non-TTY, via `--console`)**: uncolored, ANSI-free, unwrapped output (`loader:` / `reason:` / `error:`); explicit columns emit one double-space-separated line per profile without wrapping.
  - An empty directory emits 0 bytes in both `Interactive` and `Plain` `Console`.
- **TSV**: exposes `-H`/`--headers`, `-C <INSLD>`, `--columns`, and `--column` under `Output options`. All 5 columns are emitted in order by default (`-H` still writes the header row when 0 profiles exist); absent values are empty strings, and `\`, `\t`, `\n`, and `\r` are backslash-escaped:

| Order | Header | `-C` | Meaning |
| --- | --- | --- | --- |
| 1 | `index` | `I` | 1-based row index |
| 2 | `name` | `N` | Version directory name |
| 3 | `state` | `S` | `normal`, `broken`, or `failed` |
| 4 | `loaders` | `L` | Comma-and-space-separated `<Loader> <version>` entries; empty if none |
| 5 | `detail` | `D` | `vanilla`, `unrecognized`, failure summary, or empty |

- **JSON**: top-level JSON **Array** (`[]` when empty). In `json` mode, per-profile failure details are embedded in `error` and `stderr` stays 0 bytes; loader inspection failures (`failed`) still exit with status `1` after emitting the full array. All fields are fixed per item (`null` when absent):

| Field | Type | Description |
| --- | --- | --- |
| `index` | `number` | 1-based row index. |
| `name` | `string` | Version directory name. |
| `path` | `string` | Full version directory path. |
| `state` | `string` | `"normal"`, `"broken"`, or `"failed"`. |
| `modded` | `boolean \| null` | Whether the profile is modded for `normal`; `null` for `broken` / `failed`. |
| `loaders` | `array` | Array of loader objects, each with `loader` (`string`, lowercase loader ID such as `"fabric"`) and `version` (`string`). |
| `detail` | `string \| null` | `"vanilla"` / `"unrecognized"` for normal profiles without recognized loaders, `null` when loaders are recognized, or error summary for `broken` / `failed`. |
| `error` | `object \| null` | Structured `ErrorJson` object (`remote`, `message`, `causes`, `branches`, `tips`) for `broken` / `failed`; `null` for `normal`. |

```json
[{"index":1,"name":"1.21.1-fabric","path":"/Users/player/.minecraft/versions/1.21.1-fabric","state":"normal","modded":true,"loaders":[{"loader":"fabric","version":"0.16.9"}],"detail":null,"error":null}]
```

### Exit codes

- `0`: all profiles are `normal` or `broken` (including empty directories).
- `1`: any profile is `failed` (full list still emitted on `stdout`; `stderr` is 0 bytes in `JSON`), or root/scan/output error (`stdout` is 0 bytes).
- `2`: CLI argument error, `--tui`, or invalid `-C` / `--columns` / `MCPM_FORMAT`.
