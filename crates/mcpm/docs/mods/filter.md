# Mod list filter syntax (`Filter`)

`mcpm-tools mods list` and `mcpm mods list` share the `-F` / `--filter <FILTER>` syntax across TUI, Console, TSV, and JSON modes. The Filter card in TUI edits the same expression live.

[简体中文](../../docs-zh/mods/filter.md)

## Quick examples

```text
# Search any field containing "fabric"
fabric

# Exact-match loader forge or fabric, and require enabled status
@loaders (=forge | =fabric) & @status =enabled

# Match version starting with 0.6 by regex, or exact name "Sodium"
@version ~'^0\.6' | @name ='Sodium'

# Find enabled mods whose name contains "API"
@name 'API' @status =enabled
```

## Available fields

Prefix a single match value or parenthesized group with `@<field>` to restrict matching to that field (field names are case-insensitive):

| Field | Target | Description |
| --- | --- | --- |
| `@name` | Mod display name | Matches the filename stem for unrecognized files |
| `@modid` | Mod ID | Treated as empty string for unrecognized or failed rows |
| `@version` | Mod version | Treated as empty string for unrecognized or failed rows |
| `@file` | Archive path | File path or nested archive chain formatted per `--path-style` |
| `@status` | Enabled status | `enabled` (`.jar`) or `disabled` (`.jar.disabled`); nested declarations inherit the outer archive's status |
| `@loaders` | Loader names | Matches each recognized loader individually (for example `forge`, `neoforge`, `fabric`), without display brackets |

When no field prefix is given, a term searches all 6 fields above (including collapsed nested declarations) and excludes the `index` column.

## Match operators

Each term consists of an optional operator prefix and a value:

| Operator | Syntax | Matching behavior |
| --- | --- | --- |
| Contains (default) | `VALUE`, `'VALUE'`, `"VALUE"` | Case-insensitive substring match |
| Exact match | `=VALUE`, `='VALUE'`, `="VALUE"` | Case-insensitive full-value match; `=""` matches an empty field value |
| Regex match | `~'PATTERN'`, `~"PATTERN"` | Rust regular expression match, case-insensitive by default; pattern must be single- or double-quoted |

## Logical combination and precedence

Expressions support logical AND, logical OR, and parenthesized grouping (maximum nesting depth `64`):

| Syntax | Meaning | Precedence |
| --- | --- | --- |
| `(...)` | Parenthesized group controlling evaluation order or shared field scope | Highest |
| `A B` or `A & B` | Logical AND; adjacent terms separated by whitespace or `&` | Medium |
| `A \| B` | Logical OR | Lowest |

An empty expression matches all rows.

### Field scope rules

A field selector (`@field`) applies only to the immediately following single value or parenthesized group. Terms inside parentheses inherit the outer field scope unless overridden by a new field selector inside the group:

```text
# Both loaders are matched against @loaders
@loaders (forge | fabric)
@loaders (=forge | =fabric)

# First branch matches @name; second switches to exact @modid
@name (Fabric | @modid =sodium)

# Combine multiple field conditions
@status =disabled & @version ~'^1\.21'
```

In `@loaders forge | fabric`, `@loaders` applies only to `forge`, while `fabric` searches all fields; write `@loaders (forge | fabric)` to scope both terms to `@loaders`.

## Quoting, escaping, and regex rules

- **Escaping outside quotes**: Use backslash `\` to escape special characters (`@`, `(`, `)`, `&`, `\|`, `=`, `~`, `'`, `"`, `\`, and spaces). Wrap phrases containing spaces in single or double quotes for readability.
- **Escaping inside quotes**: Only the matching quote character and `\\` are unescaped; other backslashes are preserved verbatim (so regex sequences such as `\d` and `\.` need no double-escaping).
- **Regex syntax**: Uses the Rust regex engine with case-insensitive substring matching by default. Use `^` and `$` to anchor full values, and `(?-i)` for case-sensitive matching; lookaround and backreferences are not supported.

```text
# Escape @ outside quotes
@file user\@host.jar

# Escape double quotes inside double quotes
@name "He said \"hello\""

# Write regex character classes directly inside single quotes
@modid ~'^\d+$'

# Case-sensitive regex match
@name ~'(?-i)^Sodium$'
```

## Command-line examples

```sh
# Filter rows whose mod ID contains "fabric"
mcpm-tools mods list ./mods -F "@modid 'fabric'"

# Filter enabled Forge or Fabric mods
mcpm-tools mods list ./mods -F "@loaders (=forge | =fabric) & @status =enabled"

# Filter a server's mods by regex, expand nested declarations, and output TSV with headers
mcpm mods list -s ./server -E --tsv -H -F "@name ~'API$' & @status =enabled"

# Find unrecognized or failed entries with an empty version
mcpm-tools mods list ./mods -E -F '@version =""' --console
```

## Syntax errors and match scope

- **Error reporting**: Unknown field names, missing values, unquoted regexes, invalid regex syntax, unclosed quotes or parentheses, and nesting beyond 64 levels report a 1-based column number. CLI invocations exit non-zero; TUI highlights the error position live and resumes matching once the expression is valid.
- **Selection order**: In `mcpm mods list`, input selectors (`--file`, `--modid`, `--name`, or `-a`) select files first, and `-F` filters declarations within those files.
- **Collapsed and nested matching**: Console, TSV, and JSON search all declarations (including nested items); without `-E` / `--expanded`, each file emits only its first matching declaration. TUI automatically expands ancestor paths leading to matched nested items.
