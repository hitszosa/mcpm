# Mod list filter syntax

`mcpm-tools mods list` and `mcpm mods list` share the `-F` / `--filter <FILTER>` expression syntax across TUI, Console, and Raw modes. The TUI Filter card edits the same expression live.

[简体中文](../../docs-zh/mods/filter.md)

## Syntax overview

| Syntax | Meaning |
| --- | --- |
| `Fabric`, `'Fabric API'`, `"Fabric API"` | Case-insensitive substring match. |
| `=fabric`, `='Fabric API'` | Case-insensitive whole-value match. |
| `~'^Fabric.*API$'` | Rust regular expression match (case-insensitive by default; pattern must be quoted). |
| `@name`, `@modid`, `@version`, `@file`, `@status`, `@loaders` | Scope the immediately following value or parenthesized group to that field. |
| `A B`, `A & B` | Logical AND; binds tighter than OR. |
| `A \| B` | Logical OR. |
| `(A \| B) & C` | Parentheses override precedence or share a field scope. |

## Field scoping and matching

- Unscoped terms search `name`, `modid`, `version`, `file`, `status`, and `loaders` (including collapsed nested declarations), excluding `index`.
- `@loaders` matches individual loader names without brackets; `@file` matches the archive path formatted by `--path-style`; `@status` matches `enabled` or `disabled`.
- A field prefix applies only to the next value or parenthesized group. Values inside a group inherit the outer field unless an inner field overrides it:

```text
@loaders (Forge | Fabric)
@loaders (=Forge | =Fabric)
@name (Fabric | @modid =sodium)
@status =disabled & @version ~'^1\.21'
```

- In `@loaders Forge | Fabric`, only `Forge` is scoped to loaders while `Fabric` searches all fields; write `@loaders (Forge | Fabric)` to scope both.
- An empty filter matches all rows; `=""` matches an empty field value.

## Escaping and regular expressions

- **Outside quotes**: Escape `@`, `(`, `)`, `&`, `|`, `=`, `~`, single quotes, double quotes, backslashes, and spaces with `\`. Quote phrases containing spaces.
- **Inside quotes**: Only the matching quote and `\` are escaped; other backslashes stay literal (for example `~'^\d+$'`).
- **Regex behavior**: Matches substrings case-insensitively by default. Use `^` and `$` for full-value matches and `(?-i)` for case-sensitive matching. Look-around and backreferences are unsupported.

```text
@file user\@host.jar
@name "He said \"hello\""
@modid ~'^\d+$'
```

## Examples

```sh
mcpm-tools mods list ./mods -F "@modid 'fabric'"
mcpm-tools mods list ./mods -F "@loaders (=forge | =fabric) & @status =enabled"
mcpm mods list --all -F "@version ~'^0\.6' | @name ='Sodium'"
mcpm --raw mods list -E -F "@name ~'API$'" -H
```

## Interactive and CLI behavior

- Syntax errors (unknown fields, missing values, invalid regexes, unclosed quotes or parentheses) report the offending character column. CLI invocations exit non-zero; the TUI underlines the error and matches no rows until fixed.
- On server commands, input selection (`--file`, `--modid`, `--name`, `--all`) runs before filtering; `-F` filters only the selected files.
- Console and Raw search every declaration including nested mods; without `-E` / `--expanded`, each input file emits only its first matching declaration. TUI automatically expands ancestor paths leading to matching descendants.
